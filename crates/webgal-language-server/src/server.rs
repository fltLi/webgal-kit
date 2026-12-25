use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering as AtomicOrdering},
    },
    time::Duration,
};

use anyhow::anyhow;
use getset::WithSetters;
use path_tree::{Node, join, name_of, parent_of};
use rayon::prelude::*;
use strum::{Display, EnumString};
use tokio::{
    runtime::Handle,
    select,
    sync::{
        Mutex as AsyncMutex, RwLock as AsyncRwLock,
        mpsc::{UnboundedSender, unbounded_channel},
    },
    task::{JoinSet, spawn, spawn_blocking},
    time::{interval, timeout as with_timeout},
};
use tower_lsp::{Client, LanguageServer, jsonrpc, lsp_types::*};
use tracing::{debug, error, info, warn};
use webgal_language_core::resource::ResourceKind;
use webgal_language_service::{encode::*, service::*};

use crate::project::{
    DirEntry, FileSystem, FileSystemKind, GetProjectResult, LocalFileSystem, Project,
    ProjectInitializations, Workspace, load_project,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// WebGAL 语言服务器后端构建配置
///
/// 默认配置 [`Self::default`] 开启全部语言服务能力.
#[derive(Clone, WithSetters)]
pub struct BackendBuilder {
    // 服务基本能力配置
    #[getset(set_with = "pub")]
    diagnose_capability: bool,
    #[getset(set_with = "pub")]
    definition_capability: bool,
    #[getset(set_with = "pub")]
    references_capability: bool,
    #[getset(set_with = "pub")]
    document_link_capability: bool,
    #[getset(set_with = "pub")]
    color_capability: bool,
    #[getset(set_with = "pub")]
    hover_capability: bool,
    #[getset(set_with = "pub")]
    highlight_capability: bool,
    #[getset(set_with = "pub")]
    inlay_hint_capability: bool,
    #[getset(set_with = "pub")]
    complete_capability: bool,
    #[getset(set_with = "pub")]
    format_capability: bool,
    #[getset(set_with = "pub")]
    rename_capability: bool,

    // 高级配置
    #[getset(set_with = "pub")]
    diagnostic_delay: Duration, // 诊断批处理延时 (默认 500ms)
    #[getset(set_with = "pub")]
    diagnostic_timeout: Duration, // 每个项目的诊断生成的超时时间 (默认 10s)

    // 文件访问
    #[getset(set_with = "pub")]
    file_system: FileSystemKind, // 使用的文件系统类型
}

impl BackendBuilder {
    /// 依据配置创建 WebGAL 语言服务后端实例
    pub fn build(self, client: Client) -> Backend {
        Backend::with_options(client, self)
    }
}

impl Default for BackendBuilder {
    fn default() -> Self {
        Self {
            diagnose_capability: true,
            definition_capability: true,
            references_capability: true,
            document_link_capability: true,
            color_capability: true,
            hover_capability: true,
            highlight_capability: true,
            inlay_hint_capability: true,
            complete_capability: true,
            format_capability: true,
            rename_capability: true,
            diagnostic_delay: Duration::from_millis(500),
            diagnostic_timeout: Duration::from_secs(10),
            file_system: FileSystemKind::default(),
        }
    }
}

/// WebGAL 语言服务器后端
///
/// 支持工作区多项目语言服务提供.
/// 包括: 代码诊断, 语义高亮, 自动补全, 脚本格式化等功能.
#[derive(Clone)]
pub struct Backend {
    client: Client,
    file_system: Arc<dyn FileSystem + Send + Sync>, // 文件系统
    workspace: Arc<AsyncRwLock<Workspace>>,         // 管理的工作区
    initializations: Arc<AsyncMutex<ProjectInitializations>>, // 正在加载的项目, 按项目根挂取消标志
    open_ducuments: Arc<AsyncRwLock<HashSet<String>>>, // 编辑器活动文档
    diagnose_sender: Option<UnboundedSender<(String, Arc<RwLock<Project>>)>>, // 诊断服务通道
    /// 配置
    init_state: Arc<AsyncMutex<InitializationState>>,
    options: BackendBuilder,
}

#[derive(Debug, Default)]
struct InitializationState {
    workspace_folders: Option<Vec<WorkspaceFolder>>,
}

impl Backend {
    /// 创建 WebGAL 语言服务后端实例
    ///
    /// # Notes
    /// 调用此函数创建的后端将采用默认配置, 若要配置能力请改用 [`BackendBuilder::build`].
    pub fn new(client: Client) -> Self {
        Self::with_options(client, Default::default())
    }

    fn with_options(client: Client, options: BackendBuilder) -> Self {
        let file_system: Arc<dyn FileSystem + Send + Sync> = match options.file_system {
            FileSystemKind::Protocol => Arc::new(client.clone()),
            FileSystemKind::Local => Arc::new(LocalFileSystem),
            FileSystemKind::Custom(ref fs) => fs.clone(),
        };
        let workspace = Arc::new(AsyncRwLock::new(Workspace::new()));
        let diagnose_sender = options.diagnose_capability.then(|| {
            start_diagnostic_service(
                client.clone(),
                options.diagnostic_delay,
                options.diagnostic_timeout,
            )
        });

        Self {
            client,
            file_system,
            workspace,
            initializations: Default::default(),
            open_ducuments: Default::default(),
            diagnose_sender,
            init_state: Default::default(),
            options,
        }
    }

    async fn initialize_workspace(&self, root: &str) -> anyhow::Result<()> {
        debug!(%root, "Scanning workspace root");
        let mut errors = Vec::new();

        let mut stack = vec![root.to_string()];
        while let Some(root) = stack.pop() {
            let children = match self.file_system.read_dir(&root).await {
                Ok(v) => v,
                Err(error) => {
                    errors.push(anyhow!("遍历目录 `{root}` 出错: {error}"));
                    continue;
                }
            };

            for DirEntry { name, is_directory } in children {
                let path = join(&root, &name);
                if is_directory {
                    stack.push(path);
                    continue;
                }

                // 执行更改
                if name == "config.txt"
                    && let Err(error) = self.change_file(&path, FileChangeKind::Create).await
                {
                    errors.push(error);
                }
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(anyhow!("{errors:?}"))
        }
    }

    async fn initialize_workspace_folders(&self, folders: Vec<WorkspaceFolder>) {
        for WorkspaceFolder { uri, name } in folders {
            let root = uri.to_string();
            info!(%name, %root, "Initializing workspace folder");
            if let Err(error) = self.initialize_workspace(&root).await {
                error!(%name, %root, %error, "Failed to initialize workspace folder");
            }
        }
    }

    /// 加载并插入一个项目
    ///
    /// 调用方负责在进入前登记取消标志, 并在返回后移除登记.
    async fn initialize_project(
        &self,
        project_path: &str,
        cancel: &Arc<AtomicBool>,
        errors: &mut Vec<anyhow::Error>,
    ) -> anyhow::Result<()> {
        let Some(project) = load_project(
            project_path.to_string(),
            self.file_system.clone(),
            errors,
            cancel.clone(),
        )
        .await
        else {
            if !cancel.load(AtomicOrdering::Acquire) {
                let detail = errors
                    .last()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "未知错误".to_string());
                return Err(anyhow!("项目 `{project_path}` 初始化失败: {detail}"));
            }

            debug!(project = %project_path, "Project initialization cancelled");
            errors.clear();
            return Ok(());
        };

        let project = {
            let mut workspace = self.workspace.write().await;

            // 检查与插入必须在同一临界区, 避免移除事件落在两者之间.
            if cancel.load(AtomicOrdering::Acquire) {
                // 覆盖「检查通过、尚未插入」的窗口: 取消后仍在本临界区补删一次.
                workspace.remove_all_under(project_path);
                debug!(project = %project_path, "Project initialization cancelled before insert");
                errors.clear();
                return Ok(());
            }

            // 父项目优先, 丢弃此前已扫描到的全部子项目
            workspace.remove_all_under(project_path);

            match workspace.insert(project_path, project) {
                Ok(project) => project,
                Err(error) => {
                    errors.push(error);
                    return Ok(());
                }
            }
        };

        self.diagnose_project(project_path, project);
        Ok(())
    }

    async fn change_file(&self, path: &str, kind: FileChangeKind) -> anyhow::Result<()> {
        debug!(%path, %kind, "Changing file");
        let config_in_existing_project = {
            let workspace = self.workspace.read().await;
            config_in_existing_project(&workspace, path)
        };
        let is_config = name_of(path) == "config.txt";

        match kind {
            // 创建项目
            FileChangeKind::Create if is_config && !config_in_existing_project => {
                let project_path = parent_of(path);

                info!(project = %project_path, "Loading project");

                let mut errors = Vec::new();
                let cancel = self.initializations.lock().await.begin(project_path);
                let result = self
                    .initialize_project(project_path, &cancel, &mut errors)
                    .await;
                self.initializations
                    .lock()
                    .await
                    .finish(project_path, &cancel);
                result?;

                if !errors.is_empty() {
                    return Err(anyhow!("创建项目出错: {errors:?}"));
                }
            }

            // 移除项目
            FileChangeKind::Remove if is_config && !config_in_existing_project => {
                let project_path = parent_of(path);

                debug!(project = %project_path, "Removing project");
                let project = self
                    .workspace
                    .write()
                    .await
                    .remove(project_path)
                    .ok_or_else(|| anyhow!("找不到配置所在项目"))?;

                // 清理诊断
                clean_project_diagnostics(project_path, project, &self.client).await;

                // 父项目移除后重新扫描, 恢复仍然存在的子项目
                Box::pin(self.initialize_workspace(project_path)).await?;
            }

            // 创建 / 修改资源
            FileChangeKind::Create | FileChangeKind::Change => {
                let GetProjectResult {
                    project_path,
                    resource_path,
                    project,
                } = match self.workspace.read().await.get(path) {
                    Some(v) => v,
                    None => {
                        debug!(%path, "File event ignored: not in any project");
                        return Ok(());
                    }
                };
                debug!(project = %project_path, path = %resource_path, "Updating resource");

                let project = spawn_blocking({
                    let fs = self.file_system.clone();
                    let path = path.to_string();
                    move || {
                        let result = project.write().unwrap().insert(&resource_path, || {
                            Handle::current().block_on(fs.read_to_string(&path))
                        });
                        result.map(|_| project)
                    }
                })
                .await
                .unwrap()?;

                self.diagnose_project(&project_path, project);
            }

            // 移除资源
            FileChangeKind::Remove => {
                let GetProjectResult {
                    project_path,
                    resource_path,
                    project,
                } = match self.workspace.read().await.get(path) {
                    Some(v) => v,
                    None => {
                        debug!(%path, "File event ignored: not in any project");
                        return Ok(());
                    }
                };
                debug!(project = %project_path, path = %resource_path, "Removing resource");

                let project = spawn_blocking(move || {
                    let result = project.write().unwrap().remove(&resource_path);
                    result.map(|_| project)
                })
                .await
                .unwrap()?;

                self.diagnose_project(&project_path, project);
            }
        }

        Ok(())
    }

    fn diagnose_project(&self, path: &str, project: Arc<RwLock<Project>>) {
        if self.options.diagnose_capability
            && let Err(error) = self
                .diagnose_sender
                .as_ref()
                .unwrap()
                .send((path.to_string(), project))
        {
            warn!(project = %path, %error, "Failed to send diagnostic request");
        }
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> jsonrpc::Result<InitializeResult> {
        // 记录初始工作区, 等待扫描
        *self.init_state.lock().await = InitializationState {
            workspace_folders: params.workspace_folders,
        };

        // 注册服务器能力和信息
        let capabilities = ServerCapabilities {
            position_encoding: Some(PositionEncodingKind::UTF16),
            text_document_sync: Some(TextDocumentSyncCapability::Options(
                TextDocumentSyncOptions {
                    open_close: Some(true),
                    change: Some(TextDocumentSyncKind::FULL),
                    ..Default::default()
                },
            )),
            definition_provider: self
                .options
                .definition_capability
                .then(definition_capability),
            references_provider: self
                .options
                .references_capability
                .then(references_capability),
            document_link_provider: self
                .options
                .document_link_capability
                .then(document_link_capability),
            color_provider: self
                .options
                .color_capability
                .then(document_color_capability),
            hover_provider: self.options.hover_capability.then(document_capability),
            semantic_tokens_provider: self.options.highlight_capability.then(highlight_capability),
            inlay_hint_provider: self
                .options
                .inlay_hint_capability
                .then(inlay_hint_capability),
            completion_provider: self.options.complete_capability.then(complete_capability),
            document_formatting_provider: self.options.format_capability.then(format_capability),
            rename_provider: self.options.rename_capability.then(rename_capability),
            workspace: Some(WorkspaceServerCapabilities {
                workspace_folders: Some(WorkspaceFoldersServerCapabilities {
                    supported: Some(true),
                    change_notifications: Some(OneOf::Left(true)),
                }),
                ..Default::default()
            }),
            ..Default::default()
        };
        Ok(InitializeResult {
            capabilities,
            server_info: Some(ServerInfo {
                name: "webgal-language-server".to_string(),
                version: Some(VERSION.to_string()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        // 扫描并初始化工作区
        {
            let mut state = self.init_state.lock().await;
            if let Some(folders) = state.workspace_folders.take() {
                let server = self.clone();
                spawn(async move { server.initialize_workspace_folders(folders).await });
            }
        }

        // 注册监控所有文件
        let registration = Registration {
            id: "webgal-all".to_string(),
            method: "workspace/didChangeWatchedFiles".to_string(),
            register_options: Some(
                serde_json::to_value(DidChangeWatchedFilesRegistrationOptions {
                    watchers: vec![FileSystemWatcher {
                        glob_pattern: GlobPattern::String("**/*".to_string()),
                        kind: Some(WatchKind::all()),
                    }],
                })
                .unwrap(),
            ),
        };
        if let Err(error) = self.client.register_capability(vec![registration]).await {
            error!(%error, "Failed to register file watchers");
        } else {
            info!("File watcher registered for all files");
        }
    }

    async fn shutdown(&self) -> jsonrpc::Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let path = params.text_document.uri.to_string();
        let content = params.text_document.text;

        // 注册活动文档
        self.open_ducuments.write().await.insert(path.clone());

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Document opened but not in any project");
                return;
            }
        };

        // 更新资源
        let project = match spawn_blocking({
            let path = resource_path.clone();
            move || {
                let result = project.write().unwrap().insert(&path, || Ok(content));
                result.map(|_| project)
            }
        })
        .await
        .unwrap()
        {
            Ok(v) => v,
            Err(error) => {
                error!(project = %project_path, path = %resource_path, %error, "Failed to update resource on change");
                return;
            }
        };

        debug!(project = %project_path, path = %resource_path, "Updated resource via open");
        self.diagnose_project(&project_path, project);
    }

    async fn did_change(&self, mut params: DidChangeTextDocumentParams) {
        let path = params.text_document.uri.to_string();
        let Some(TextDocumentContentChangeEvent { text: content, .. }) =
            params.content_changes.pop()
        else {
            return;
        };

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Document changed but not in any project");
                return;
            }
        };

        // 更新资源
        let project = match spawn_blocking({
            let path = resource_path.clone();
            move || {
                let result = project.write().unwrap().insert(&path, || Ok(content));
                result.map(|_| project)
            }
        })
        .await
        .unwrap()
        {
            Ok(v) => v,
            Err(error) => {
                error!(project = %project_path, path = %resource_path, %error, "Failed to update resource on change");
                return;
            }
        };

        debug!(project = %project_path, path = %resource_path, "Updated resource via change");
        self.diagnose_project(&project_path, project);
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let path = params.text_document.uri.to_string();

        // 签出活动文档
        self.open_ducuments.write().await.remove(&path);

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Document closed but not in any project");
                return;
            }
        };

        // 如果文件不存在于磁盘, 就移除映射
        if let Ok(result) = self.file_system.exists(&path).await
            && !result.exists_file()
        {
            if let Err(error) = spawn_blocking({
                let resource_path = resource_path.clone();
                move || project.write().unwrap().remove(&resource_path)
            })
            .await
            .unwrap()
            {
                error!(project = %project_path, path = %resource_path, %error, "Failed to remove resource on change");
            } else {
                debug!(project = %project_path, path = %resource_path, "Removed resource via close");
            }
            return;
        }

        // 重置资源为磁盘内容
        let project = match spawn_blocking({
            let fs = self.file_system.clone();
            let resource_path = resource_path.clone();
            move || {
                let result = project.write().unwrap().insert(&resource_path, || {
                    Handle::current().block_on(fs.read_to_string(&path))
                });
                result.map(|_| project)
            }
        })
        .await
        .unwrap()
        {
            Ok(v) => v,
            Err(error) => {
                error!(project = %project_path, path = %resource_path, %error, "Failed to update resource on change");
                return;
            }
        };

        debug!(project = %project_path, path = %resource_path, "Updated resource via close");
        self.diagnose_project(&project_path, project);
    }

    async fn did_change_watched_files(&self, params: DidChangeWatchedFilesParams) {
        let mut changes: Vec<_> = params
            .changes
            .into_iter()
            .filter_map(|FileEvent { uri, typ }| {
                let path = uri.to_string();
                if let Ok(kind) = FileChangeKind::try_from(typ) {
                    Some((path, kind))
                } else {
                    warn!(%path, "Unknown file event `{typ:?}`");
                    None
                }
            })
            .collect();

        FileChangeKind::sort_changes(&mut changes);

        for (path, kind) in changes {
            // 过滤活动文档
            if self.open_ducuments.read().await.contains(&path) {
                continue;
            }

            if let Err(error) = self.change_file(&path, kind).await {
                error!(%path, %kind, %error, "Failed to update file");
            }
        }
    }

    async fn did_change_workspace_folders(&self, params: DidChangeWorkspaceFoldersParams) {
        let WorkspaceFoldersChangeEvent { added, removed } = params.event;
        let server = self.clone();
        spawn(async move {
            // 先取消, 让正在读取资源的项目初始化尽早停手
            for WorkspaceFolder { uri, name } in &removed {
                let root = uri.to_string();
                let count = server.initializations.lock().await.cancel_under(&root);
                if count > 0 {
                    debug!(%name, %root, count, "Cancelled project initializations");
                }
            }

            // 再清掉工作区中已经插入的项目
            for WorkspaceFolder { uri, name } in &removed {
                let root = uri.to_string();
                info!(%name, %root, "Workspace folder removed");
                server.workspace.write().await.remove_all_under(&root);
            }

            // 最后初始化新增的目录, 保证新任务发生在旧状态清理之后
            if !added.is_empty() {
                info!(count = added.len(), "Workspace folders added");
                server.initialize_workspace_folders(added).await;
            }
        });
    }

    // -------- service --------

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> jsonrpc::Result<Option<GotoDefinitionResponse>> {
        if !self.options.definition_capability {
            warn!("Definition capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params
            .text_document_position_params
            .text_document
            .uri
            .to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Definition requested but not in any project");
                return Ok(None);
            }
        };

        let definitions = spawn_blocking(move || {
            // 校验路径
            let (kind, scene_path) = ResourceKind::from_path(&resource_path);
            if kind != ResourceKind::Scene {
                debug!(project = %project_path, path = %resource_path, "Definition skipped: not a scene file");
                return None;
            }

            let project = project.read().unwrap();
            let Some(Node::Item(scene)) = project.resource().scene.get(scene_path) else {
                debug!(project = %project_path, %scene_path, "Scene not found for definition");
                return None;
            };

            // 转到定义
            info!(project = %project_path, %path, "Goto definition");
            let position = position_utf16_to_utf8(
                scene,
                params.text_document_position_params.position,
            );
            let definitions = definition(scene_path, position, &project)?;
            let mut definitions = definitions.to_locations(&project_path);
            locations_utf8_to_utf16(&project, &project_path, &mut definitions);
            Some(definitions)
        })
        .await
        .unwrap();

        Ok(definitions.map(GotoDefinitionResponse::Array))
    }

    async fn references(&self, params: ReferenceParams) -> jsonrpc::Result<Option<Vec<Location>>> {
        if !self.options.references_capability {
            warn!("References capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document_position.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "References requested but not in any project");
                return Ok(None);
            }
        };

        let references = spawn_blocking(move || {
            // 校验路径
            let (kind, scene_path) = ResourceKind::from_path(&resource_path);
            if kind != ResourceKind::Scene {
                debug!(project = %project_path, path = %resource_path, "References skipped: not a scene file");
                return None;
            }

            let project = project.read().unwrap();
            let Some(Node::Item(scene)) = project.resource().scene.get(scene_path) else {
                debug!(project = %project_path, path = %scene_path, "Scene not found for references");
                return None;
            };

            // 查找引用
            info!(project = %project_path, %path, "Find references");
            let position = position_utf16_to_utf8(
                scene,
                params.text_document_position.position,
            );
            let references = references(scene_path, position, &project)?;
            let mut references = references.to_locations(&project_path);
            locations_utf8_to_utf16(&project, &project_path, &mut references);
            Some(references)
        })
        .await
        .unwrap();

        Ok(references)
    }

    async fn document_link(
        &self,
        params: DocumentLinkParams,
    ) -> jsonrpc::Result<Option<Vec<DocumentLink>>> {
        if !self.options.document_link_capability {
            warn!("Document link capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Document links requested but not in any project");
                return Ok(None);
            }
        };

        let links = spawn_blocking(move || {
            let (kind, resource_path) = ResourceKind::from_path(&resource_path);
            let project = project.read().unwrap();

            match kind {
                ResourceKind::Scene => {
                    let Some(Node::Item(scene)) = project.resource().scene.get(resource_path) else {
                        debug!(project = %project_path, %resource_path, "Scene not found for document links");
                        return None;
                    };
                    info!(project = %project_path, %resource_path, "Collecting document links");
                    let mut links = document_links(resource_path, &project)?.to_links(&project_path);
                    document_links_utf8_to_utf16(scene, &mut links);
                    Some(links)
                }

                ResourceKind::Config => {
                    let config = project.config();
                    info!(project = %project_path, "Collecting config document links");
                    let mut links =
                        document_links_config(config, &project).to_links(&project_path);
                    document_links_utf8_to_utf16(config, &mut links);
                    Some(links)
                }

                _ => {
                    debug!(project = %project_path, path = %resource_path, "Document links: unsupported resource");
                    None
                }
            }
        })
        .await
        .unwrap();

        Ok(links)
    }

    async fn document_color(
        &self,
        params: DocumentColorParams,
    ) -> jsonrpc::Result<Vec<ColorInformation>> {
        if !self.options.color_capability {
            warn!("Color capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Document colors requested but not in any project");
                return Ok(Vec::new());
            }
        };

        let colors = spawn_blocking(move || {
            // 校验路径
            let (kind, scene_path) = ResourceKind::from_path(&resource_path);
            if kind != ResourceKind::Scene {
                debug!(project = %project_path, path = %resource_path, "Document colors skipped: not a scene file");
                return None;
            }

            let project = project.read().unwrap();
            let Some(Node::Item(scene)) = project.resource().scene.get(scene_path) else {
                debug!(project = %project_path, %scene_path, "Scene not found for document colors");
                return None;
            };

            // 收集颜色字面量
            info!(project = %project_path, %scene_path, "Collecting document colors");
            let mut colors = document_color(scene_path, &project)?;
            document_colors_utf8_to_utf16(scene, &mut colors);
            Some(colors)
        })
        .await
        .unwrap();

        Ok(colors.unwrap_or_default())
    }

    async fn color_presentation(
        &self,
        params: ColorPresentationParams,
    ) -> jsonrpc::Result<Vec<ColorPresentation>> {
        if !self.options.color_capability {
            warn!("Color capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Color presentation requested but not in any project");
                return Ok(Vec::new());
            }
        };

        let presentations = spawn_blocking(move || {
            // 校验路径
            let (kind, scene_path) = ResourceKind::from_path(&resource_path);
            if kind != ResourceKind::Scene {
                debug!(project = %project_path, path = %resource_path, "Color presentation skipped: not a scene file");
                return None;
            }

            let project = project.read().unwrap();
            let Some(Node::Item(scene)) = project.resource().scene.get(scene_path) else {
                debug!(project = %project_path, %scene_path, "Scene not found for color presentation");
                return None;
            };

            // 生成颜色的规范写法
            info!(project = %project_path, %scene_path, "Presenting color");
            let span = range_utf16_to_utf8(scene, params.range);
            let mut presentations = color_presentation(scene_path, span, params.color, &project)?;
            color_presentations_utf8_to_utf16(scene, &mut presentations);
            Some(presentations)
        })
        .await
        .unwrap();

        Ok(presentations.unwrap_or_default())
    }

    async fn hover(&self, params: HoverParams) -> jsonrpc::Result<Option<Hover>> {
        if !self.options.hover_capability {
            warn!("Hover capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params
            .text_document_position_params
            .text_document
            .uri
            .to_string();

        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Documenting requested but not in any project");
                return Ok(None);
            }
        };

        let documentation = spawn_blocking(move || {
            let (kind, path) = ResourceKind::from_path(&resource_path);
            let project = project.read().unwrap();

            match kind {
                ResourceKind::Config => {
                    info!(project = %project_path, path = %resource_path, "Documenting config");
                    let config = project.config();
                    let position = position_utf16_to_utf8(config, params.text_document_position_params.position);
                    let mut documentation = document_config(config, position)?;
                    document_utf8_to_utf16(config, &mut documentation);
                    Some(documentation)
                }

                ResourceKind::Scene => {
                    let Some(Node::Item(scene)) = project.resource().scene.get(path) else {
                        debug!(project = %project_path, %path, "Scene not found for documenting");
                        return None;
                    };
                    info!(project = %project_path, %path, "Documenting content");
                    let position = position_utf16_to_utf8(scene, params.text_document_position_params.position);
                    let mut documentation = document(scene, position)?;
                    document_utf8_to_utf16(scene, &mut documentation);
                    Some(documentation)
                }

                _ => {
                    debug!(project = %project_path, path = %resource_path, "Documenting skipped: unsupported resource");
                    None
                }
            }
        })
        .await
        .unwrap();

        Ok(documentation)
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> jsonrpc::Result<Option<SemanticTokensResult>> {
        if !self.options.highlight_capability {
            warn!("Highlighting capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Highlighting requested but not in any project");
                return Ok(None);
            }
        };

        let tokens = spawn_blocking(move || {
            let (kind, path) = ResourceKind::from_path(&resource_path);
            let project = project.read().unwrap();

            match kind {
                ResourceKind::Config => {
                    info!(project = %project_path, path = %resource_path, "Highlight config");
                    let config = project.config();
                    let mut tokens = highlight_config(config);
                    highlights_utf8_to_utf16(config, &mut tokens);
                    Some(tokens)
                }

                ResourceKind::Scene => {
                    let Some(Node::Item(scene)) = project.resource().scene.get(path) else {
                        debug!(project = %project_path, %path, "Scene not found for highlighting");
                        return None;
                    };
                    info!(project = %project_path, %path, "Highlight scene");
                    let mut tokens = highlight(scene);
                    highlights_utf8_to_utf16(scene, &mut tokens);
                    Some(tokens)
                }

                _ => {
                    debug!(project = %project_path, path = %resource_path, "Highlighting skipped: unsupported resource");
                    None
                }
            }
        })
        .await
        .unwrap();

        Ok(tokens.map(|tokens| {
            SemanticTokensResult::Tokens(SemanticTokens {
                data: tokens,
                ..Default::default()
            })
        }))
    }

    async fn semantic_tokens_range(
        &self,
        params: SemanticTokensRangeParams,
    ) -> jsonrpc::Result<Option<SemanticTokensRangeResult>> {
        if !self.options.highlight_capability {
            warn!("Highlighting range capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Highlighting range requested but not in any project");
                return Ok(None);
            }
        };

        let tokens = spawn_blocking(move || {
            let (kind, path) = ResourceKind::from_path(&resource_path);
            let project = project.read().unwrap();

            match kind {
                ResourceKind::Config => {
                    info!(project = %project_path, path = %resource_path, "Highlight config range");
                    let config = project.config();
                    let span = range_utf16_to_utf8(config, params.range);
                    let mut tokens = highlight_config_range(config, span);
                    highlights_utf8_to_utf16(config, &mut tokens);
                    Some(tokens)
                }

                ResourceKind::Scene => {
                    let Some(Node::Item(scene)) = project.resource().scene.get(path) else {
                        debug!(project = %project_path, %path, "Scene not found for highlighting range");
                        return None;
                    };
                    info!(project = %project_path, %path, "Highlight range scene");
                    let span = range_utf16_to_utf8(scene, params.range);
                    let mut tokens = highlight_range(scene, span);
                    highlights_utf8_to_utf16(scene, &mut tokens);
                    Some(tokens)
                }

                _ => {
                    debug!(project = %project_path, path = %resource_path, "Highlighting range skipped: unsupported resource");
                    None
                }
            }
        })
        .await
        .unwrap();

        Ok(tokens.map(|tokens| {
            SemanticTokensRangeResult::Tokens(SemanticTokens {
                data: tokens,
                ..Default::default()
            })
        }))
    }

    async fn inlay_hint(&self, params: InlayHintParams) -> jsonrpc::Result<Option<Vec<InlayHint>>> {
        if !self.options.inlay_hint_capability {
            warn!("Inlay hinting capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Inlay hinting requested but not in any project");
                return Ok(None);
            }
        };

        let hints = spawn_blocking(move || {
            // 校验路径
            let (kind, path) = ResourceKind::from_path(&resource_path);
            if kind != ResourceKind::Scene {
                debug!(project = %project_path, path = %resource_path, "Inlay hinting skipped: not a scene file");
                return None;
            }

            let project = project.read().unwrap();
            let Some(Node::Item(scene)) = project.resource().scene.get(path) else {
                debug!(project = %project_path, %path, "Inlay hinting not found for highlighting");
                return None;
            };

            // 生成补全
            info!(project = %project_path, %path, "Inlay hinting scene");
            let span = range_utf16_to_utf8(scene, params.range);
            let mut hints = inlay_hint(path, span, &project)?;
            inlay_hints_utf8_to_utf16(scene, &mut hints);
            Some(hints)
        })
        .await
        .unwrap();

        Ok(hints)
    }

    async fn completion(
        &self,
        params: CompletionParams,
    ) -> jsonrpc::Result<Option<CompletionResponse>> {
        if !self.options.complete_capability {
            warn!("Completion capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document_position.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Completion requested but not in any project");
                return Ok(None);
            }
        };

        let completions = spawn_blocking(move || {
            let (kind, path) = ResourceKind::from_path(&resource_path);
            let project = project.read().unwrap();

            match kind {
                ResourceKind::Config => {
                    info!(project = %project_path, path = %resource_path, "Completing config");
                    let config = project.config();
                    let position = position_utf16_to_utf8(config, params.text_document_position.position);
                    let mut completions = complete_config(config, position, &project);
                    completions_utf8_to_utf16(config, &mut completions);
                    Some(completions)
                }

                ResourceKind::Scene => {
                    let Some(Node::Item(scene)) = project.resource().scene.get(path) else {
                        debug!(project = %project_path, %path, "Scene not found for completion");
                        return None;
                    };
                    info!(project = %project_path, %path, "Completing input");
                    let position = position_utf16_to_utf8(scene, params.text_document_position.position);
                    let mut completions = complete(scene, position, &project);
                    completions_utf8_to_utf16(scene, &mut completions);
                    Some(completions)
                }

                _ => {
                    debug!(project = %project_path, path = %resource_path, "Completing skipped: unsupported resource");
                    None
                }
            }
        })
        .await
        .unwrap();

        Ok(completions.map(CompletionResponse::Array))
    }

    async fn formatting(
        &self,
        params: DocumentFormattingParams,
    ) -> jsonrpc::Result<Option<Vec<TextEdit>>> {
        if !self.options.format_capability {
            warn!("Formatting capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Formatting requested but not in any project");
                return Ok(None);
            }
        };

        let edits = spawn_blocking(move || {
            let (kind, path) = ResourceKind::from_path(&resource_path);
            let project = project.read().unwrap();

            match kind {
                ResourceKind::Config => {
                    info!(project = %project_path, path = %resource_path, "Formatting config");
                    let config = project.config();
                    let mut edits = format_config(config);
                    text_edits_utf8_to_utf16(config, &mut edits);
                    Some(edits)
                }

                ResourceKind::Scene => {
                    let Some(Node::Item(scene)) = project.resource().scene.get(path) else {
                        debug!(project = %project_path, %path, "Scene not found for formatting");
                        return None;
                    };
                    info!(project = %project_path, %path, "Formatting scene");
                    let mut edits = format(scene);
                    text_edits_utf8_to_utf16(scene, &mut edits);
                    Some(edits)
                }

                _ => {
                    debug!(project = %project_path, path = %resource_path, "Formatting skipped: unsupported resource");
                    None
                }
            }
        })
        .await
        .unwrap();

        Ok(edits)
    }

    async fn prepare_rename(
        &self,
        params: TextDocumentPositionParams,
    ) -> jsonrpc::Result<Option<PrepareRenameResponse>> {
        if !self.options.rename_capability {
            warn!("Rename capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Prepare rename requested but not in any project");
                return Ok(None);
            }
        };

        let response = spawn_blocking(move || {
            // 校验路径
            let (kind, scene_path) = ResourceKind::from_path(&resource_path);
            if kind != ResourceKind::Scene {
                debug!(project = %project_path, path = %resource_path, "Prepare rename skipped: not a scene file");
                return None;
            }

            let project = project.read().unwrap();
            let Some(Node::Item(scene)) = project.resource().scene.get(scene_path) else {
                debug!(project = %project_path, %scene_path, "Scene not found for prepare rename");
                return None;
            };

            // 判定光标处是否可重命名
            info!(project = %project_path, %scene_path, "Prepare rename");
            let position = position_utf16_to_utf8(scene, params.position);
            Some(
                prepare_rename(scene_path, position, &project).map(|(range, placeholder)| {
                    PrepareRenameResponse::RangeWithPlaceholder {
                        range: range_utf8_to_utf16(scene, range),
                        placeholder,
                    }
                }),
            )
        })
        .await
        .unwrap();

        match response {
            // 不在项目内 / 不是场景文件: 交由客户端决定
            None => Ok(None),
            Some(Ok(response)) => Ok(Some(response)),
            // 光标处不支持重命名: 报错让客户端提示并禁止改名
            Some(Err(error)) => Err(jsonrpc::Error::invalid_params(error.to_string())),
        }
    }

    async fn rename(&self, params: RenameParams) -> jsonrpc::Result<Option<WorkspaceEdit>> {
        if !self.options.rename_capability {
            warn!("Rename capability disabled, rejecting request");
            return Err(jsonrpc::Error::method_not_found());
        }

        let path = params.text_document_position.text_document.uri.to_string();

        // 查找项目
        let GetProjectResult {
            project_path,
            resource_path,
            project,
        } = match self.workspace.read().await.get(&path) {
            Some(v) => v,
            None => {
                debug!(%path, "Rename requested but not in any project");
                return Ok(None);
            }
        };

        let response = spawn_blocking(move || {
            // 校验路径
            let (kind, scene_path) = ResourceKind::from_path(&resource_path);
            if kind != ResourceKind::Scene {
                debug!(project = %project_path, path = %resource_path, "Rename skipped: not a scene file");
                return None;
            }

            let project = project.read().unwrap();
            let Some(Node::Item(scene)) = project.resource().scene.get(scene_path) else {
                debug!(project = %project_path, %scene_path, "Scene not found for rename");
                return None;
            };

            // 收集全项目待替换位置
            info!(project = %project_path, %scene_path, "Renaming symbol");
            let position = position_utf16_to_utf8(scene, params.text_document_position.position);
            let positions = match rename(scene_path, position, &params.new_name, &project) {
                Ok(positions) => positions,
                Err(error) => return Some(Err(error)),
            };

            // 按场景分组为文本编辑 (区间逐场景转换为 UTF-16)
            let scene_root = join(&project_path, "scene");
            let mut changes: HashMap<Url, Vec<TextEdit>> = HashMap::new();
            for (target_path, range) in positions {
                let Some(target) = project.resource().scene.get(&target_path).and_then(Node::as_item)
                else {
                    continue;
                };
                let Some(uri) = join(&scene_root, &target_path).parse().ok() else {
                    continue;
                };

                let edit = TextEdit {
                    range,
                    new_text: params.new_name.clone(),
                };
                changes
                    .entry(uri)
                    .or_default()
                    .push(text_edit_utf8_to_utf16(target, edit));
            }

            Some(Ok(WorkspaceEdit {
                changes: Some(changes),
                ..Default::default()
            }))
        })
        .await
        .unwrap();

        match response {
            // 不在项目内 / 不是场景文件: 交由客户端决定
            None => Ok(None),
            Some(Ok(edit)) => Ok(Some(edit)),
            // 符号不支持重命名 / 名称不合法 / 名称冲突
            Some(Err(error)) => Err(jsonrpc::Error::invalid_params(error.to_string())),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Display, EnumString)]
pub enum FileChangeKind {
    Create,
    Change,
    Remove,
}

impl FileChangeKind {
    fn sort_changes(changes: &mut [(String, Self)]) {
        changes.sort_by(|(left_path, left_kind), (right_path, right_kind)| {
            let order = |kind| match kind {
                Self::Remove => 0,
                Self::Change => 1,
                Self::Create => 2,
            };

            match (left_kind, right_kind) {
                (Self::Remove, Self::Remove) => right_path.cmp(left_path),
                (Self::Change, Self::Change) => Ordering::Equal,
                (Self::Create, Self::Create) => left_path.cmp(right_path),
                _ => order(*left_kind).cmp(&order(*right_kind)),
            }
        });
    }
}

impl TryFrom<FileChangeType> for FileChangeKind {
    type Error = ();

    fn try_from(value: FileChangeType) -> Result<Self, Self::Error> {
        match value {
            FileChangeType::CREATED => Ok(Self::Create),
            FileChangeType::CHANGED => Ok(Self::Change),
            FileChangeType::DELETED => Ok(Self::Remove),
            _ => Err(()),
        }
    }
}

fn config_in_existing_project(workspace: &Workspace, path: &str) -> bool {
    name_of(path) == "config.txt"
        && workspace
            .get(path)
            .is_some_and(|result| result.project_path != parent_of(path))
}

/// 启动诊断推送服务
///
/// 通过管道发送推送任务 (项目完整路径 + 项目).
/// 任务自动去重, 每隔 500ms 集中处理一次, 避免大量更新阻塞程序.
fn start_diagnostic_service(
    client: Client,
    delay: Duration,
    timeout: Duration,
) -> UnboundedSender<(String, Arc<RwLock<Project>>)> {
    let (sender, mut receiver) = unbounded_channel();

    tokio::spawn(async move {
        let mut pending: HashMap<String, _> = HashMap::new();
        let mut interval = interval(delay);

        loop {
            select! {
                Some((path, project)) = receiver.recv() => {
                    debug!(project = %path, "Diagnostic request enqueued");
                    pending.insert(path, project);
                }

                _ = interval.tick() => {
                    if pending.is_empty() {
                        continue;
                    }

                    debug!(count = pending.len(), "Processing diagnostic batch");
                    let tasks: JoinSet<_> = pending
                        .drain()
                        .map(|(path, project)| {
                            let client = client.clone();
                            async move {
                                if with_timeout(
                                    timeout,
                                    publish_project_diagnostics(path.clone(), project, client),
                                ).await.is_err() {
                                    warn!(project = %path, "Diagnostic generation timed out");
                                }
                            }
                        })
                        .collect();
                    tasks.join_all().await;
                }
            }
        }
    });

    sender
}

async fn clean_project_diagnostics(path: &str, project: Arc<RwLock<Project>>, client: &Client) {
    debug!(project = %path, "Cleaning diagnostics for project");
    let scene_folder_path = join(path, "scene");
    let uris: Vec<_> = spawn_blocking(move || {
        project
            .read()
            .unwrap()
            .resource()
            .scene
            .iter_recursively()
            .map(|(path, _)| join(&scene_folder_path, path).parse().unwrap())
            .collect()
    })
    .await
    .unwrap();
    for uri in uris {
        client.publish_diagnostics(uri, Vec::default(), None).await;
    }
}

/// 生成并推送一个项目的诊断
async fn publish_project_diagnostics(path: String, project: Arc<RwLock<Project>>, client: Client) {
    info!(project = %path, "Diagnosing project");
    let scene_folder_path = join(&path, "scene");

    // 生成诊断
    let diagnostics: Vec<_> = spawn_blocking(move || {
        diagnose_project(&project.read().unwrap())
            .into_par_iter()
            .map(|(path, scene, mut diagnostics)| {
                let uri = join(&scene_folder_path, path).parse().unwrap();
                diagnostics_utf8_to_utf16(scene, &mut diagnostics);
                (uri, diagnostics)
            })
            .collect()
    })
    .await
    .unwrap();

    // 推送诊断
    for (uri, diagnostics) in diagnostics {
        client.publish_diagnostics(uri, diagnostics, None).await;
    }
}

#[cfg(test)]
mod tests {
    // This module is generated by AI.

    use super::*;

    #[test]
    fn file_changes_sort_by_kind_and_path() {
        let mut changes = vec![
            ("file:///C:/z.txt".to_string(), FileChangeKind::Create),
            ("file:///C:/b.txt".to_string(), FileChangeKind::Change),
            ("file:///C:/a.txt".to_string(), FileChangeKind::Remove),
            ("file:///C:/c.txt".to_string(), FileChangeKind::Create),
            ("file:///C:/z.txt".to_string(), FileChangeKind::Remove),
            ("file:///C:/a.txt".to_string(), FileChangeKind::Change),
        ];

        FileChangeKind::sort_changes(&mut changes);

        assert_eq!(
            changes,
            vec![
                ("file:///C:/z.txt".to_string(), FileChangeKind::Remove),
                ("file:///C:/a.txt".to_string(), FileChangeKind::Remove),
                ("file:///C:/b.txt".to_string(), FileChangeKind::Change),
                ("file:///C:/a.txt".to_string(), FileChangeKind::Change),
                ("file:///C:/c.txt".to_string(), FileChangeKind::Create),
                ("file:///C:/z.txt".to_string(), FileChangeKind::Create),
            ]
        );
    }

    fn insert_project(workspace: &mut Workspace, path: &str) {
        workspace.insert(path, Project::default()).unwrap();
    }

    #[test]
    fn config_route_distinguishes_project_and_resource() {
        let mut workspace = Workspace::new();
        insert_project(&mut workspace, "file:///C:/workspace/project");
        insert_project(&mut workspace, "file:///C:/workspace/child");

        assert!(!config_in_existing_project(
            &workspace,
            "file:///C:/workspace/new/config.txt"
        ));
        assert!(config_in_existing_project(
            &workspace,
            "file:///C:/workspace/project/child/config.txt"
        ));
        assert!(!config_in_existing_project(
            &workspace,
            "file:///C:/workspace/project/config.txt"
        ));
        assert!(!config_in_existing_project(
            &workspace,
            "file:///C:/workspace/project/scene/start.txt"
        ));
    }

    #[test]
    fn parent_project_replaces_discovered_child_projects() {
        let mut workspace = Workspace::new();
        insert_project(&mut workspace, "file:///C:/workspace/child");

        workspace.remove_all_under("file:///C:/workspace");
        insert_project(&mut workspace, "file:///C:/workspace");

        let result = workspace
            .get("file:///C:/workspace/child/scene/start.txt")
            .unwrap();
        assert_eq!(result.project_path, "file:///C:/workspace");
        assert_eq!(result.resource_path, "child/scene/start.txt");
    }

    #[test]
    fn removing_parent_allows_child_project_to_be_discovered_again() {
        let mut workspace = Workspace::new();
        insert_project(&mut workspace, "file:///C:/workspace");

        workspace.remove("file:///C:/workspace").unwrap();
        insert_project(&mut workspace, "file:///C:/workspace/child");

        let result = workspace
            .get("file:///C:/workspace/child/scene/start.txt")
            .unwrap();
        assert_eq!(result.project_path, "file:///C:/workspace/child");
        assert_eq!(result.resource_path, "scene/start.txt");
    }
}
