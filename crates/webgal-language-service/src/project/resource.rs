//! 项目场景和资源信息

use path_tree::{Folder, canonicalize, join, parent_of};
use webgal_language_core::{
    config::Config,
    element::AnimationList,
    resource::{FigureInfo, FigureKind, Live2dModel, ResourceInfo, ResourceKind, WmdlModel},
    sentence::Scene,
};

use crate::project::{self, Error, ErrorKind, FigureError, try_canonicalize};

/// 项目资源表
#[derive(Debug, Default)]
pub struct ResourceTable {
    // 场景
    pub scene: Folder<Scene>,
    // 动画
    // TODO: 将动画查找逻辑改为查询 animationTable.json
    pub animation: Folder<AnimationList>,
    // 立绘和图像
    pub background: Folder<()>,
    pub figure: Folder<FigureInfo>,
    // 音视频
    pub bgm: Folder<()>,
    pub vocal: Folder<()>,
    pub video: Folder<()>,
}

impl ResourceTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// 获取立绘文件 (自动处理 WMDL 子模型重定向)
    pub fn get_figure_redirected(&self, path: &str) -> Option<&FigureInfo> {
        match self.figure.get(path)?.as_item()? {
            FigureInfo::Wmdl { import } => {
                let path = canonicalize(join(parent_of(path), import))?;
                self.figure.get(&path)?.as_item()
            }
            info => Some(info),
        }
    }

    /// 检查动画是否存在
    ///
    /// 在动画目录 (非递归) 查找 `{animation}.json` 是否存在.
    pub fn contains_animation(&self, animation: &str) -> bool {
        self.animation.contains(&format!("{animation}.json"))
    }

    /// 获取动画
    ///
    /// 在动画目录 (非递归) 查找 `{animation}.json` 是否存在.
    pub fn get_animation(&self, animation: &str) -> Option<&AnimationList> {
        self.animation.get(&format!("{animation}.json"))?.as_item()
    }
}

impl FromIterator<Resource> for ResourceTable {
    /// 初始化资源表
    ///
    /// # Behavior
    /// * 调用者需要保证资源路径的正确性, 边界情况见 [`Folder::from_vec`].
    ///
    /// # Performance
    /// 并发使用 [`Folder::from_vec`] 构建各资源目录, 比逐一插入更快.
    fn from_iter<I: IntoIterator<Item = Resource>>(iter: I) -> Self {
        macro_rules! initialize {
            ($iter:expr; $(
                $variant:ident($path:ident $(, $value:ident)?)
                    => $folder:ident: $resources:ident($item:expr)
            ),+ $(,)?) => {{
                $(let mut $resources = Vec::new();)+

                for resource in $iter {
                    match resource {
                        $(
                            Resource::$variant($path $(, $value)?) => {
                                $resources.push(($path, $item));
                            }
                        )+
                        Resource::Config(_) => {}
                    }
                }

                $(let mut $folder = Folder::new();)+
                rayon::scope(|scope| {
                    $({
                        let output = &mut $folder;
                        let resources = $resources;
                        scope.spawn(move |_| {
                            *output = Folder::from_vec(resources);
                        });
                    })+
                });

                Self { $($folder,)+ }
            }};
        }

        initialize!(iter;
            Scene(path, scene) => scene: scene_resources(scene),
            Animation(path, animation) => animation: animation_resources(animation),
            Background(path) => background: background_resources(()),
            Figure(path, figure) => figure: figure_resources(figure),
            Bgm(path) => bgm: bgm_resources(()),
            Vocal(path) => vocal: vocal_resources(()),
            Video(path) => video: video_resources(()),
        )
    }
}

/// 解析后的资源项
pub enum Resource {
    Config(Config),
    // 场景
    Scene(String, Scene),
    // 动画
    Animation(String, AnimationList),
    // 立绘和图像
    Background(String),
    Figure(String, FigureInfo),
    // 音视频
    Bgm(String),
    Vocal(String),
    Video(String),
}

impl Resource {
    /// 解析资源类型和内容
    pub fn new<F>(path: &str, f: F) -> project::Result<Option<Self>>
    where
        F: FnOnce() -> anyhow::Result<String>,
    {
        let path = try_canonicalize(path)?;
        let info = ResourceInfo::from_path(&path);
        if !info.is_relevant_file() {
            return Ok(None);
        }

        let make_error = |detail| Error {
            path: path.clone(),
            kind: info.kind,
            detail,
        };
        let ResourceInfo { kind, path, .. } = info;

        let resource = match kind {
            ResourceKind::Config => {
                let content = f().map_err(ErrorKind::Content).map_err(make_error)?;
                let config = Config::from_str(&content);
                Some(Self::Config(config))
            }

            ResourceKind::Scene => {
                let content = f().map_err(ErrorKind::Content).map_err(make_error)?;
                let scene = Scene::from_str(content);
                Some(Self::Scene(path.to_string(), scene))
            }

            ResourceKind::Animation if path != "animationTable.json" => {
                let content = f().map_err(ErrorKind::Content).map_err(make_error)?;
                let animation = serde_json::from_str(&content)
                    .map_err(ErrorKind::AnimationParse)
                    .map_err(make_error)?;
                Some(Self::Animation(path.to_string(), animation))
            }

            ResourceKind::Figure => {
                let info = Self::new_figure(path, f).map_err(make_error)?;
                Some(Self::Figure(path.to_string(), info))
            }

            ResourceKind::Background => Some(Self::Background(path.to_string())),
            ResourceKind::Bgm => Some(Self::Bgm(path.to_string())),
            ResourceKind::Vocal => Some(Self::Vocal(path.to_string())),
            ResourceKind::Video => Some(Self::Video(path.to_string())),

            _ => None,
        };
        Ok(resource)
    }

    /// 仅依据路径判断资源是否需要读取内容
    pub fn needs_content(path: &str) -> project::Result<bool> {
        let path = try_canonicalize(path)?;
        let info = ResourceInfo::from_path(&path);
        if !info.is_relevant_file() {
            return Ok(false);
        }

        let needs_content = match info.kind {
            ResourceKind::Config | ResourceKind::Scene => true,
            ResourceKind::Animation => info.path != "animationTable.json",
            ResourceKind::Figure => matches!(
                FigureKind::from_path(info.path).0,
                FigureKind::Live2d | FigureKind::Wmdl
            ),
            _ => false,
        };
        Ok(needs_content)
    }

    pub fn kind(&self) -> ResourceKind {
        match self {
            Self::Config(_) => ResourceKind::Config,
            Self::Scene(..) => ResourceKind::Scene,
            Self::Animation(..) => ResourceKind::Animation,
            Self::Background(_) => ResourceKind::Background,
            Self::Figure(..) => ResourceKind::Figure,
            Self::Bgm(_) => ResourceKind::Bgm,
            Self::Vocal(_) => ResourceKind::Vocal,
            Self::Video(_) => ResourceKind::Video,
        }
    }

    pub fn path(&self) -> &str {
        match self {
            Self::Config(_) => "config.txt",
            Self::Scene(path, _) => path,
            Self::Animation(path, _) => path,
            Self::Background(path) => path,
            Self::Figure(path, _) => path,
            Self::Bgm(path) => path,
            Self::Vocal(path) => path,
            Self::Video(path) => path,
        }
    }

    /// 获取相对于项目根目录的完整资源路径
    pub fn full_path(&self) -> String {
        match self {
            Self::Config(_) => self.path().to_string(),
            Self::Scene(..) => format!("scene/{}", self.path()),
            Self::Animation(..) => format!("animation/{}", self.path()),
            Self::Background(_) => format!("background/{}", self.path()),
            Self::Figure(..) => format!("figure/{}", self.path()),
            Self::Bgm(_) => format!("bgm/{}", self.path()),
            Self::Vocal(_) => format!("vocal/{}", self.path()),
            Self::Video(_) => format!("video/{}", self.path()),
        }
    }

    fn new_figure<F>(path: &str, f: F) -> Result<FigureInfo, ErrorKind>
    where
        F: FnOnce() -> anyhow::Result<String>,
    {
        // 定位模型
        let (kind, _) = FigureKind::from_path(path);

        // 解析模型类型和信息
        let info = match kind {
            FigureKind::Live2d => {
                let content = f().map_err(ErrorKind::Content)?;
                match serde_json::from_str::<Live2dModel>(&content) {
                    Ok(model) => model.to_info(),
                    Err(_) => FigureInfo::default(), // 回退到图片
                }
            }
            FigureKind::Wmdl => {
                let content = f().map_err(ErrorKind::Content)?;
                let model: WmdlModel =
                    serde_json::from_str(&content).map_err(FigureError::WmdlParse)?;
                model.to_info()
            }
            _ => kind.try_to_info().unwrap_or_default(),
        };
        Ok(info)
    }
}
