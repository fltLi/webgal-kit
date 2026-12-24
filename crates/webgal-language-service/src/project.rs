use std::result;

use getset::Getters;
use path_tree::{Entry, Folder, Node, canonicalize};
use webgal_language_core::{
    config::Config,
    element::AnimationList,
    resource::{ResourceInfo, ResourceKind},
    sentence::Scene,
};
use webgal_simulate::ProjectView;

pub use error::*;
pub use ident::*;
pub use resource::*;
pub use variable::*;

mod error;
mod ident;
mod resource;
mod variable;

/// WebGAL 项目信息
#[derive(Debug, Default, Getters)]
pub struct Project {
    #[getset(get = "pub")]
    config: Config,
    #[getset(get = "pub")]
    resource: ResourceTable,
    #[getset(get = "pub")]
    ident: IdentTable,
    #[getset(get = "pub")]
    variable: VariableTable,
}

impl Project {
    pub fn new(config: impl Into<Config>) -> Self {
        Self {
            config: config.into(),
            resource: ResourceTable::new(),
            ident: IdentTable::new(),
            variable: VariableTable::default(),
        }
    }

    /// 创建带有初始资源的项目
    ///
    /// # Behavior
    /// * 调用者需要保证资源路径的正确性, 边界情况见 [`Folder::from_vec`].
    /// * 位于中的项目配置 [`Resource::Config`] 会忽略, 请显式传入.
    ///
    /// # Performance
    /// 并发使用 [`Folder::from_vec`] 构建各资源目录, 比逐一插入更快.
    pub fn with_resources<I>(config: impl Into<Config>, resources: I) -> Self
    where
        I: IntoIterator<Item = Resource>,
    {
        let mut project = Self {
            config: config.into(),
            resource: ResourceTable::from_iter(resources),
            ..Default::default()
        };
        project.rebuild_idents();
        project.rebuild_variables();
        project
    }

    /// 插入 / 修改项目文件
    ///
    /// # Arguments
    /// * **path** - 文件相对于项目根目录的路径.
    /// * **f** - 获取文件内容 (字符串).
    ///
    /// # Behavior
    /// * 按需获取文件内容 (属于资源类型 + 该类型需要解析文件内容 + 路径正确).
    pub fn insert<F>(&mut self, path: &str, f: F) -> Result<()>
    where
        F: FnOnce() -> anyhow::Result<String>,
    {
        if let Some(resource) = Resource::new(path, f)? {
            self.insert_resource(resource)?;
        }
        Ok(())
    }

    /// 插入 / 修改已解析的项目资源
    ///
    /// # Behavior
    /// * `resource` 必须由 [`Resource::new`] 成功解析得到, 路径已规范化且相对于对应资源目录.
    /// * 不校验手动构造的资源与其路径是否匹配.
    pub fn insert_resource(&mut self, resource: Resource) -> Result<()> {
        let kind = resource.kind();
        let path = resource.path().to_string();
        let full_path = resource.full_path();
        let make_error = |detail| Error {
            path: full_path.clone(),
            kind,
            detail,
        };

        match resource {
            Resource::Config(config) => self.config = config,
            Resource::Scene(_, scene) => {
                let entry = try_entry_of(&path, &mut self.resource.scene).map_err(make_error)?;

                let rebuild_variables = if let Entry::Occupied(o) = &entry {
                    let old_scene = o
                        .get()
                        .as_item()
                        .expect("场景条目已在 [`try_entry_of`] 校验");

                    let (_, changed) = rayon::join(
                        || self.ident.remove_scene(old_scene),
                        || is_scene_variables_changed(old_scene, &scene),
                    );
                    changed
                } else {
                    true
                };

                self.ident.insert_scene(&scene);
                entry.insert_entry(Node::Item(scene));

                if rebuild_variables {
                    self.rebuild_variables();
                }
            }

            Resource::Animation(_, animation) => {
                try_insert(&path, animation, &mut self.resource.animation).map_err(make_error)?;
            }
            Resource::Background(_) => {
                try_insert(&path, (), &mut self.resource.background).map_err(make_error)?;
            }
            Resource::Figure(_, figure) => {
                try_insert(&path, figure, &mut self.resource.figure).map_err(make_error)?;
            }
            Resource::Bgm(_) => {
                try_insert(&path, (), &mut self.resource.bgm).map_err(make_error)?;
            }
            Resource::Vocal(_) => {
                try_insert(&path, (), &mut self.resource.vocal).map_err(make_error)?;
            }
            Resource::Video(_) => {
                try_insert(&path, (), &mut self.resource.video).map_err(make_error)?;
            }
        }

        Ok(())
    }

    /// 移除项目文件或目录
    ///
    /// # Arguments
    /// * **path** - 文件或目录相对于项目根目录的路径.
    pub fn remove(&mut self, path: &str) -> Result<()> {
        let path = try_canonicalize(path)?;
        let info = ResourceInfo::from_path(&path);

        if !info.is_relevant_file() {
            return Ok(());
        }

        let make_error = |detail| Error {
            path: path.clone(),
            kind: info.kind,
            detail,
        };
        let ResourceInfo { kind, path, .. } = info;

        match kind {
            ResourceKind::Config => return Err(make_error(ErrorKind::RemoveConfig)),

            ResourceKind::Scene => {
                let scene = try_remove(path, &mut self.resource.scene).map_err(make_error)?;
                self.ident.remove_scene(&scene);
                self.rebuild_variables();
            }

            ResourceKind::Animation => {
                if path != "animationTable.json" {
                    try_remove(path, &mut self.resource.animation).map_err(make_error)?;
                }
            }

            ResourceKind::Background => {
                try_remove(path, &mut self.resource.background).map_err(make_error)?;
            }

            ResourceKind::Figure => {
                try_remove(path, &mut self.resource.figure).map_err(make_error)?;
            }

            ResourceKind::Bgm => {
                try_remove(path, &mut self.resource.bgm).map_err(make_error)?;
            }

            ResourceKind::Vocal => {
                try_remove(path, &mut self.resource.vocal).map_err(make_error)?;
            }

            ResourceKind::Video => {
                try_remove(path, &mut self.resource.video).map_err(make_error)?;
            }

            ResourceKind::Other => {}
        }

        Ok(())
    }

    fn rebuild_idents(&mut self) {
        self.ident.clear();
        self.resource
            .scene
            .iter_recursively()
            .filter_map(|(_, node)| node.as_item())
            .for_each(|scene| self.ident.insert_scene(scene));
    }

    fn rebuild_variables(&mut self) {
        self.variable = VariableTable::build(
            self.resource
                .scene
                .iter_recursively()
                .filter_map(|(path, node)| Some((path, node.as_item()?))),
        );
    }
}

impl<'a> ProjectView<'a> for &'a Project {
    fn get_config(&self) -> &'a Config {
        self.config()
    }

    fn get_scene(&self, path: &str) -> Option<&'a Scene> {
        self.resource().scene.get(path)?.as_item()
    }

    fn iter_scenes(&self) -> impl Iterator<Item = (String, &'a Scene)> + Send {
        self.resource()
            .scene
            .iter_recursively()
            .filter_map(|(path, scene)| Some((path, scene.as_item()?)))
    }

    fn get_animation(&self, name: &str) -> Option<&'a AnimationList> {
        self.resource().get_animation(name)
    }
}

fn try_canonicalize(path: &str) -> Result<String> {
    let make_error = |error| Error {
        path: path.to_string(),
        kind: ResourceKind::Other,
        detail: ErrorKind::InvalidPath(error),
    };
    let path = canonicalize(path).ok_or_else(|| make_error(PathError::OutsideRoot))?;
    if path.is_empty() {
        return Err(make_error(PathError::IsFolder));
    }
    Ok(path)
}

fn try_entry_of<'a, 'p, T>(
    path: &'p str,
    folder: &'a mut Folder<T>,
) -> result::Result<Entry<'a, 'p, T>, ErrorKind> {
    let entry = folder
        .entry(path)
        .map_err(|_| ErrorKind::InvalidPath(PathError::CrashFile))?;
    if matches!(&entry, Entry::Occupied(o) if o.get().is_folder()) {
        return Err(ErrorKind::InvalidPath(PathError::IsFolder));
    }
    Ok(entry)
}

fn try_insert<T>(path: &str, item: T, folder: &mut Folder<T>) -> result::Result<(), ErrorKind> {
    let entry = try_entry_of(path, folder)?;
    entry.insert_entry(Node::Item(item));
    Ok(())
}

fn try_remove<T>(path: &str, folder: &mut Folder<T>) -> result::Result<T, ErrorKind> {
    let entry = folder
        .entry(path)
        .map_err(|_| ErrorKind::InvalidPath(PathError::CrashFile))?;
    match entry {
        Entry::Vacant(_) => Err(ErrorKind::InvalidPath(PathError::NotFound)),
        Entry::Occupied(o) => o
            .remove()
            .into_item()
            .ok_or(ErrorKind::InvalidPath(PathError::IsFolder)),
    }
}

#[cfg(test)]
mod tests {
    // This module is generated by AI.

    use super::*;

    #[test]
    fn insert_resource_uses_resource_relative_path_and_rebuilds_variables() {
        let mut project = Project::new(Config::default());
        let resource = Resource::new("scene/start.txt", || Ok("setVar:count=1;".to_string()))
            .unwrap()
            .unwrap();

        project.insert_resource(resource).unwrap();

        assert!(project.resource.scene.contains("start.txt"));
        assert!(project.variable.contains_key("count"));
    }

    #[test]
    fn insert_keeps_non_content_resource_kinds_in_their_tables() {
        let mut project = Project::new(Config::default());

        for path in [
            "background/bg.png",
            "bgm/theme.mp3",
            "vocal/voice.wav",
            "video/movie.mp4",
        ] {
            project.insert(path, || unreachable!()).unwrap();
        }

        assert!(project.resource.background.contains("bg.png"));
        assert!(project.resource.bgm.contains("theme.mp3"));
        assert!(project.resource.vocal.contains("voice.wav"));
        assert!(project.resource.video.contains("movie.mp4"));
    }
}
