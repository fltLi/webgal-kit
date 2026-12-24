//! 文件访问 (提供基于 LSP 扩展协议和本地文件系统的默认实现)

use std::{io, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use derive_more::{From, Into};
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tower_lsp::{Client, lsp_types::request::Request};

/// 支持文件访问的类型
#[async_trait::async_trait]
pub trait FileSystem {
    /// 查询文件或目录是否存在
    async fn exists(&self, path: &str) -> Result<ExistsResult>;

    /// 读取目录
    ///
    /// # Behavior
    /// * 只读取单层目录, 不递归遍历.
    /// * 路径不合法, 目录不存在等情况返回错误, 而非空列表.
    async fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>>;

    /// 读取文件
    async fn read_to_string(&self, path: &str) -> Result<String>;
}

#[async_trait::async_trait]
impl<T> FileSystem for Arc<T>
where
    T: FileSystem + Send + Sync + ?Sized,
{
    async fn exists(&self, path: &str) -> Result<ExistsResult> {
        self.as_ref().exists(path).await
    }

    async fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>> {
        self.as_ref().read_dir(path).await
    }

    async fn read_to_string(&self, path: &str) -> Result<String> {
        self.as_ref().read_to_string(path).await
    }
}

/// 文件或目录存在性查询结果
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into, Serialize, Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub struct ExistsResult {
    pub exists: bool,
    pub is_directory: bool,
}

impl ExistsResult {
    pub fn is_file(&self) -> bool {
        !self.is_directory
    }

    pub fn exists_file(&self) -> bool {
        self.exists && self.is_file()
    }

    pub fn exists_directory(&self) -> bool {
        self.exists && self.is_directory
    }
}

/// 路径条目, 包含节点名称及类型
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, From, Into, Serialize, Deserialize,
)]
#[serde(rename_all = "camelCase")]
pub struct DirEntry {
    pub name: String,
    pub is_directory: bool,
}

impl DirEntry {
    pub fn is_file(&self) -> bool {
        !self.is_directory
    }

    pub fn as_file(&self) -> Option<&str> {
        self.is_file().then_some(&self.name)
    }

    pub fn into_file(self) -> Option<String> {
        self.is_file().then_some(self.name)
    }

    pub fn as_directory(&self) -> Option<&str> {
        self.is_directory.then_some(&self.name)
    }

    pub fn into_directory(self) -> Option<String> {
        self.is_directory.then_some(self.name)
    }
}

/// 文件系统类型
#[derive(Clone, Default)]
pub enum FileSystemKind {
    #[default]
    Protocol,
    Local,
    Custom(Arc<dyn FileSystem + Send + Sync>),
}

// -------- local --------

/// 本地文件访问封装
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalFileSystem;

impl LocalFileSystem {
    fn local_path(uri: &str) -> PathBuf {
        let path = percent_decode_str(uri.strip_prefix("file://").unwrap_or(uri))
            .decode_utf8_lossy()
            .into_owned();

        #[cfg(windows)]
        let path = match path.strip_prefix('/') {
            Some(path)
                if path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                    && path.as_bytes().get(1) == Some(&b':') =>
            {
                path
            }
            _ => path.as_str(),
        };

        PathBuf::from(path)
    }
}

#[async_trait::async_trait]
impl FileSystem for LocalFileSystem {
    /// 查询文件或目录是否存在
    async fn exists(&self, path: &str) -> Result<ExistsResult> {
        match fs::metadata(Self::local_path(path)).await {
            Ok(metadata) => Ok(ExistsResult {
                exists: true,
                is_directory: metadata.is_dir(),
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(ExistsResult {
                exists: false,
                is_directory: false,
            }),
            Err(error) => Err(error).with_context(|| format!("无法访问本地路径 `{path}`")),
        }
    }

    /// 读取目录
    async fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>> {
        let mut entries = fs::read_dir(Self::local_path(path))
            .await
            .with_context(|| format!("无法读取本地目录 `{path}`"))?;
        let mut result = Vec::new();

        while let Some(entry) = entries
            .next_entry()
            .await
            .with_context(|| format!("无法读取本地目录 `{path}`"))?
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_directory = entry
                .file_type()
                .await
                .with_context(|| format!("无法读取本地目录 `{path}` 下的 `{name}` 类型"))?
                .is_dir();
            result.push(DirEntry { name, is_directory });
        }

        result.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(result)
    }

    /// 读取文件
    async fn read_to_string(&self, path: &str) -> Result<String> {
        fs::read_to_string(Self::local_path(path))
            .await
            .with_context(|| format!("无法读取本地文件 `{path}`"))
    }
}

// -------- client --------

#[async_trait::async_trait]
impl FileSystem for Client {
    /// 查询文件或目录是否存在
    ///
    /// # Requests
    /// 该方法通过自定义请求 `workspace/fs/stat` 与客户端通信.
    /// * 请求参数
    ///   ```json
    ///   { "uri": "file:///..." }
    ///   ```
    /// * 成功响应
    ///   ```json
    ///   { "type": "file", "size": 123, "mtime": 0, "ctime": 0 }
    ///   或 `null` 表示资源不存在.
    ///   ```
    async fn exists(&self, path: &str) -> Result<ExistsResult> {
        let params = StatParams {
            uri: path.to_string(),
        };
        let result = self.send_request::<StatRequest>(params).await?;
        Ok(result
            .map(|stat| ExistsResult {
                exists: true,
                is_directory: stat.file_type == FileType::Directory,
            })
            .unwrap_or(ExistsResult {
                exists: false,
                is_directory: false,
            }))
    }

    /// 读取目录
    ///
    /// # Requests
    /// 该方法通过自定义请求 `workspace/fs/readDirectory` 与客户端通信.
    /// * 请求参数
    ///   ```json
    ///   { "uri": "file:///..." }
    ///   ```
    /// * 成功响应
    ///   ```json
    ///   [{ "uri": "file:///...", "name": "start.txt", "type": "file" }]
    ///   ```
    async fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>> {
        let params = ReadDirectoryParams {
            uri: path.to_string(),
        };
        let entries = self.send_request::<ReadDirectoryRequest>(params).await?;

        let mut entries: Vec<_> = entries
            .into_iter()
            .map(|entry| DirEntry {
                name: entry.name,
                is_directory: entry.file_type == FileType::Directory,
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));

        Ok(entries)
    }

    /// 读取文件
    ///
    /// # Requests
    /// 该方法通过自定义请求 `workspace/fs/readFile` 与客户端通信.
    /// * 请求参数
    ///   ```json
    ///   { "uri": "file:///...", "encoding": "utf-8" }
    ///   ```
    /// * 成功响应
    ///   ```json
    ///   { "content": "文件内容字符串", "encoding": "utf-8" }
    ///   ```
    async fn read_to_string(&self, path: &str) -> Result<String> {
        let params = ReadFileParams {
            uri: path.to_string(),
            encoding: FileEncoding::Utf8,
        };
        let result = self.send_request::<ReadFileRequest>(params).await?;
        Ok(result.content)
    }
}

struct StatRequest;

impl Request for StatRequest {
    type Params = StatParams;
    type Result = Option<FileStat>;
    const METHOD: &'static str = "workspace/fs/stat";
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatParams {
    uri: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum FileType {
    File,
    Directory,
    SymbolicLink,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileStat {
    #[serde(rename = "type")]
    file_type: FileType,
    size: u64,
    mtime: Option<u64>,
    ctime: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
enum FileEncoding {
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "base64")]
    Base64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProtocolDirEntry {
    uri: String,
    name: String,
    #[serde(rename = "type")]
    file_type: FileType,
    size: Option<u64>,
    mtime: Option<u64>,
}

struct ReadDirectoryRequest;

impl Request for ReadDirectoryRequest {
    type Params = ReadDirectoryParams;
    type Result = Vec<ProtocolDirEntry>;
    const METHOD: &'static str = "workspace/fs/readDirectory";
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadDirectoryParams {
    uri: String,
}

struct ReadFileRequest;

impl Request for ReadFileRequest {
    type Params = ReadFileParams;
    type Result = ReadFileResult;
    const METHOD: &'static str = "workspace/fs/readFile";
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadFileParams {
    uri: String,
    encoding: FileEncoding,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadFileResult {
    content: String,
    encoding: FileEncoding,
    size: Option<u64>,
    mtime: Option<u64>,
    etag: Option<String>,
}
