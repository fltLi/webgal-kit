//! 工作区多项目管理与路由

use std::{
    borrow::Cow,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Result, anyhow};
use derive_more::{From, Into};
use path_tree::{Entry, Folder, Node, PATH_SEPARATORS, join, split_path_once};
use percent_encoding::percent_decode_str;

use crate::project::Project;

/// WebGAL 项目工作区管理
#[derive(Debug, Default)]
pub struct Workspace {
    projects: Folder<Arc<RwLock<Project>>>,
}

impl Workspace {
    pub fn new() -> Self {
        Self::default()
    }

    /// 获取资源所在项目
    ///
    /// # Arguments
    /// * **path** - 资源规范 URI.
    ///
    /// # Behavior
    /// * 相对路径 (`.`, `..`) 将被视为目录名, 而不执行跳跃.
    pub fn get(&self, path: &str) -> Option<GetProjectResult> {
        let path = decode_uri(path);
        let (root, mut remain) = split_root(&path);
        remain = remain.trim_start_matches(PATH_SEPARATORS);

        let mut folder = &self.projects;
        if !root.is_empty() {
            folder = folder.get(root)?.as_folder()?;
        }

        while !remain.is_empty() {
            let (name, next_remain) = split_path_once(remain);
            remain = next_remain.unwrap_or("");

            match folder.get(name) {
                Some(Node::Item(project)) => {
                    let len = path.len() - remain.len();

                    return Some(GetProjectResult {
                        project_path: path[..len].trim_end_matches(PATH_SEPARATORS).to_string(),
                        resource_path: remain.trim_end_matches(PATH_SEPARATORS).to_string(),
                        project: project.clone(),
                    });
                }

                Some(Node::Folder(next)) => {
                    folder = next;
                }

                _ => break,
            }
        }

        None
    }

    /// 插入项目
    ///
    /// # Arguments
    /// * **path** - 项目根目录规范 URI.
    ///
    /// # Errors
    /// 插入位置父目录或子目录已存在项目时报错 (禁止嵌套).
    ///
    /// # Behavior
    /// * 相对路径 (`.`, `..`) 将被视为目录名, 而不执行跳跃.
    pub fn insert(&mut self, path: &str, project: Project) -> Result<Arc<RwLock<Project>>> {
        let path = canonicalize(path);
        let entry = match self
            .projects
            .entry(&path)
            .map_err(|_| anyhow!("项目 `{path}` 不能嵌套于其他项目下"))?
        {
            Entry::Occupied(_) => return Err(anyhow!("项目 `{path}` 下不能有嵌套子项目")),
            Entry::Vacant(v) => v,
        };
        let project = Arc::new(RwLock::new(project));
        entry.insert_entry(Node::Item(project.clone()));
        Ok(project)
    }

    /// 删除项目
    ///
    /// # Arguments
    /// * **path** - 项目根目录规范 URI.
    ///
    /// # Behavior
    /// * 相对路径 (`.`, `..`) 将被视为目录名, 而不执行跳跃.
    pub fn remove(&mut self, path: &str) -> Option<Arc<RwLock<Project>>> {
        let path = canonicalize(path);
        let entry = self.projects.entry(&path).ok()?;
        if let Entry::Occupied(o) = entry
            && o.get().is_item()
        {
            Some(o.remove().into_item().unwrap())
        } else {
            None
        }
    }

    /// 移除根目录下的全部项目
    ///
    /// # Arguments
    /// * **root** - 目录规范 URI.
    ///
    /// # Behavior
    /// * 相对路径 (`.`, `..`) 将被视为目录名, 而不执行跳跃.
    pub fn remove_all_under(&mut self, root: &str) -> Option<Node<Arc<RwLock<Project>>>> {
        let root = canonicalize(root);
        self.projects.remove(&root)
    }
}

#[derive(Debug, Clone, Default, From, Into)]
pub struct GetProjectResult {
    /// 项目根目录的 URI
    pub project_path: String,
    /// 资源相对于项目根目录的路径
    pub resource_path: String,
    pub project: Arc<RwLock<Project>>,
}

/// 转码 URI 为 UTF-8 (失败时回退)
fn decode_uri(path: &str) -> Cow<'_, str> {
    percent_decode_str(path)
        .decode_utf8()
        .unwrap_or(Cow::Borrowed(path))
}

fn split_root(path: &str) -> (&str, &str) {
    path.split_once("://").unwrap_or(("", path))
}

/// 整理规范 URI (形如 `root://...`) 为 `root/...`, 并编码为 UTF-8
pub fn canonicalize(path: &str) -> String {
    let path = decode_uri(path);
    let (root, path) = split_root(&path);
    join(root, path)
}

// -------- project init --------

/// 正在进行的项目初始化任务
///
/// 每个任务在开始加载项目时登记一个取消标志, 结束后按 `Arc` 句柄移除自己那一项.
/// 标志以 `Release` 置位, 读取方以 `Acquire` 检查.
#[derive(Debug, Default)]
pub struct ProjectInitializations {
    folders: Folder<Arc<AtomicBool>>,
}

impl ProjectInitializations {
    pub fn new() -> Self {
        Self::default()
    }

    /// 登记一个项目初始化任务并返回其取消标志
    ///
    /// # Behavior
    /// * 同一根已有任务时先置位旧标志, 避免旧任务继续往工作区插入项目.
    /// * 祖先路径上已有任务时先置位旧标志, 再把该节点展开为目录.
    pub fn begin(&mut self, root: &str) -> Arc<AtomicBool> {
        let path = canonicalize(root);
        let flag = Arc::new(AtomicBool::new(false));

        match self.folders.entry(&path) {
            Ok(Entry::Occupied(mut entry)) => {
                let old = entry.insert(Node::Item(flag.clone()));
                Self::cancel_node(&old);
            }
            Ok(Entry::Vacant(entry)) => {
                entry.insert(Node::Item(flag.clone()));
            }
            Err((_, node)) => {
                Self::cancel_node(node);
                *node = Node::new_folder();
                self.folders.insert(&path, Node::Item(flag.clone()));
            }
        }

        flag
    }

    /// 取消根目录下全部项目初始化任务, 返回被取消的任务数量
    ///
    /// 标志与注册项一并回收; 任务结束时的 [`Self::finish`] 会因 `Arc` 不同而跳过.
    pub fn cancel_under(&mut self, root: &str) -> usize {
        let Some(node) = self.folders.remove(&canonicalize(root)) else {
            return 0;
        };
        Self::cancel_node(&node)
    }

    /// 移除已结束任务登记的标志
    ///
    /// # Behavior
    /// * 只有当前登记的仍是同一个 `Arc` 时才移除, 避免误删同路径的新任务.
    pub fn finish(&mut self, root: &str, flag: &Arc<AtomicBool>) {
        let path = canonicalize(root);
        let is_current = self
            .folders
            .get(&path)
            .and_then(Node::as_item)
            .is_some_and(|current| Arc::ptr_eq(current, flag));
        if is_current {
            self.folders.remove(&path);
        }
    }

    /// 置位节点及其子树中全部初始化标志, 返回数量
    fn cancel_node(node: &Node<Arc<AtomicBool>>) -> usize {
        let mut count = 0;
        for (_, node) in node.iter_recursively() {
            if let Node::Item(flag) = node {
                flag.store(true, Ordering::Release);
                count += 1;
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    // This module is generated by AI.

    use super::*;

    // -------- helpers --------

    fn make_project() -> Project {
        Project::default()
    }

    fn insert_project(ws: &mut Workspace, uri: &str) -> Arc<RwLock<Project>> {
        ws.insert(uri, make_project()).unwrap()
    }

    // -------- uri --------

    #[test]
    fn decode_uri_to_utf8() {
        assert_eq!(decode_uri("hello"), "hello");
        assert_eq!(decode_uri("hello%20world"), "hello world");
        assert_eq!(decode_uri("%E4%BD%A0%E5%A5%BD"), "你好");
        assert_eq!(
            decode_uri("file:///C:/%E6%96%87%E4%BB%B6"),
            "file:///C:/文件"
        );
        assert_eq!(decode_uri("%FF"), "%FF");
    }

    #[test]
    fn canonicalize_uri() {
        assert_eq!(canonicalize("file:///C:/game"), "file/C:/game");
        assert_eq!(
            canonicalize("file:///C:/%E6%96%87%E4%BB%B6"),
            "file/C:/文件"
        );
        assert_eq!(canonicalize("C:/%20game"), "C:/ game");
    }

    // -------- insert and get --------

    #[test]
    fn insert_and_get_simple() {
        let mut ws = Workspace::new();
        let proj_arc = insert_project(&mut ws, "file:///C:/game");

        let result = ws.get("file:///C:/game/scene/start.txt").unwrap();
        assert_eq!(result.project_path, "file:///C:/game");
        assert_eq!(result.resource_path, "scene/start.txt");
        assert!(Arc::ptr_eq(&result.project, &proj_arc));
    }

    #[test]
    fn get_project_root_itself() {
        let mut ws = Workspace::new();
        let proj_arc = insert_project(&mut ws, "file:///C:/game");

        let result = ws.get("file:///C:/game").unwrap();
        assert_eq!(result.project_path, "file:///C:/game");
        assert_eq!(result.resource_path, "");
        assert!(Arc::ptr_eq(&result.project, &proj_arc));
    }

    #[test]
    fn get_with_trailing_slash() {
        let mut ws = Workspace::new();
        insert_project(&mut ws, "file:///C:/game");

        let result = ws.get("file:///C:/game/scene/start.txt/").unwrap();
        // Trailing slash should be stripped from resource_path
        assert_eq!(result.resource_path, "scene/start.txt");
    }

    #[test]
    fn get_decoded_paths() {
        let mut ws = Workspace::new();
        let project_path = "file:///C:/%E6%B8%B8%E6%88%8F/%E9%A1%B9%E7%9B%AE";
        insert_project(&mut ws, project_path);

        let resource_uri =
            "file:///C:/%E6%B8%B8%E6%88%8F/%E9%A1%B9%E7%9B%AE/%E5%9C%BA%E6%99%AF/start.txt";
        let result = ws.get(resource_uri).unwrap();
        assert_eq!(result.project_path, "file:///C:/游戏/项目");
        assert_eq!(result.resource_path, "场景/start.txt");
    }

    #[test]
    fn insert_without_scheme() {
        let mut ws = Workspace::new();
        insert_project(&mut ws, "C:/game");

        let result = ws.get("C:/game/scene/start.txt").unwrap();
        assert_eq!(result.project_path, "C:/game");
        assert_eq!(result.resource_path, "scene/start.txt");
    }

    // -------- nested projects are disallowed --------

    #[test]
    fn insert_nested_project_disallowed() {
        let mut ws = Workspace::new();
        // Insert parent project
        insert_project(&mut ws, "file:///C:/workspace");
        // Attempt to insert child project should fail
        let result = ws.insert("file:///C:/workspace/sub", make_project());
        assert!(result.is_err());
    }

    #[test]
    fn insert_parent_over_child_disallowed() {
        let mut ws = Workspace::new();
        // Insert child project first
        insert_project(&mut ws, "file:///C:/workspace/sub");
        // Attempt to insert parent project should also fail
        let result = ws.insert("file:///C:/workspace", make_project());
        assert!(result.is_err());
    }

    // -------- not found --------

    #[test]
    fn get_not_found() {
        let mut ws = Workspace::new();
        insert_project(&mut ws, "file:///C:/game");

        assert!(ws.get("file:///D:/other").is_none());
        assert!(ws.get("file:///C:/gam").is_none());

        let result = ws.get("file:///C:/game/../outside").unwrap();
        assert_eq!(result.resource_path, "../outside");
    }

    // -------- remove --------

    #[test]
    fn remove_project() {
        let mut ws = Workspace::new();
        insert_project(&mut ws, "file:///C:/game");

        let removed = ws.remove("file:///C:/game");
        assert!(removed.is_some());

        assert!(ws.get("file:///C:/game/scene/start.txt").is_none());
    }

    #[test]
    fn remove_all_under() {
        let mut ws = Workspace::new();
        // Insert two projects under the same root (but not nested)
        insert_project(&mut ws, "file:///C:/root/proj1");
        insert_project(&mut ws, "file:///C:/root/proj2");

        let removed_node = ws.remove_all_under("file:///C:/root");
        assert!(removed_node.is_some());

        assert!(ws.get("file:///C:/root/proj1/scene/a.txt").is_none());
        assert!(ws.get("file:///C:/root/proj2/scene/b.txt").is_none());
    }

    // -------- project init --------

    #[test]
    fn cancel_under_cancels_sibling_tasks_only() {
        let mut tasks = ProjectInitializations::new();
        let first = tasks.begin("file:///C:/workspace/project1");
        let second = tasks.begin("file:///C:/workspace/project2");
        let other = tasks.begin("file:///D:/other");

        assert_eq!(tasks.cancel_under("file:///C:/workspace"), 2);
        assert!(first.load(Ordering::Acquire));
        assert!(second.load(Ordering::Acquire));
        assert!(!other.load(Ordering::Acquire));
    }

    #[test]
    fn begin_parent_cancels_nested_task() {
        let mut tasks = ProjectInitializations::new();
        let child = tasks.begin("file:///C:/workspace/child");
        let parent = tasks.begin("file:///C:/workspace");

        assert!(child.load(Ordering::Acquire));
        assert!(!parent.load(Ordering::Acquire));

        // 子任务已被 begin 取消并回收, 只剩父任务.
        assert_eq!(tasks.cancel_under("file:///C:/workspace"), 1);
    }

    #[test]
    fn begin_child_cancels_ancestor_task() {
        let mut tasks = ProjectInitializations::new();
        let parent = tasks.begin("file:///C:/workspace");
        let child = tasks.begin("file:///C:/workspace/child");

        assert!(parent.load(Ordering::Acquire));
        assert!(!child.load(Ordering::Acquire));

        // 祖先任务已被 begin 取消并展开为目录, 只剩子任务.
        assert_eq!(tasks.cancel_under("file:///C:/workspace"), 1);
    }

    #[test]
    fn begin_same_root_cancels_previous_task() {
        let mut tasks = ProjectInitializations::new();
        let old = tasks.begin("file:///C:/workspace");
        let new = tasks.begin("file:///C:/workspace");

        assert!(old.load(Ordering::Acquire));
        assert!(!new.load(Ordering::Acquire));
    }

    #[test]
    fn finish_keeps_replacement_task() {
        let mut tasks = ProjectInitializations::new();
        let old = tasks.begin("file:///C:/workspace");
        let new = tasks.begin("file:///C:/workspace");

        tasks.finish("file:///C:/workspace", &old);
        assert!(!new.load(Ordering::Acquire));

        // 旧任务的 finish 没有删掉新任务的登记: 取消仍能命中.
        assert_eq!(tasks.cancel_under("file:///C:/workspace"), 1);
        assert!(new.load(Ordering::Acquire));
    }

    #[test]
    fn finish_removes_current_task() {
        let mut tasks = ProjectInitializations::new();
        let flag = tasks.begin("file:///C:/workspace");
        tasks.finish("file:///C:/workspace", &flag);

        assert_eq!(tasks.cancel_under("file:///C:/workspace"), 0);
    }
}
