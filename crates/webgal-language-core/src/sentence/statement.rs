use std::{
    borrow::Cow,
    fmt::{self, Write},
    str::FromStr,
};

use expression::Expression;
use regex::Regex;
#[cfg(feature = "serde")]
use serde::Serialize;
use webgal_sentence_macro::Sentence;

use crate::{
    element::*,
    resource::{FigureKind, ResourceKind},
    sentence::{Error, FromPrimary, PrimarySentence, SentenceExt},
    util::{write_joined, write_joined_with},
};

// -------- 常规演出 --------

/// 普通对话语句
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
pub struct SaySentence {
    pub content: Vec<String>,
    pub speaker: Option<String>,
    // 效果
    pub vocal: Option<String>,
    pub figure: Option<FigureId>,
    pub font_size: FontSize,
    // 控制
    pub concat: bool,
    pub notend: bool,
    pub when: Option<Expression>,
}

/// 切换背景语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(command = "changeBg", validate = Self::validate)]
pub struct ChangeBackgroundSentence {
    #[sentence(content, resource = Background)]
    pub background: Option<String>,
    // 效果
    pub transform: Option<Transform>,
    #[sentence(resource = animation_resource_of)]
    pub enter: Option<String>,
    #[sentence(resource = animation_resource_of)]
    pub exit: Option<String>,
    #[sentence(default)]
    pub ease: Ease,
    // 鉴赏
    pub unlockname: Option<String>,
    #[sentence(require = ["unlockname"])]
    pub series: Option<String>,
    // 控制
    pub duration: Option<u32>,
    #[sentence(rename = "enterDuration", require = ["enter"])]
    pub enter_duration: Option<u32>,
    #[sentence(rename = "exitDuration", require = ["exit"])]
    pub exit_duration: Option<u32>,
    #[sentence(forward, variant = { "continue": Continue, "next": Next })]
    pub forward: Forward,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 切换立绘语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "changeFigure",
    validate = Self::validate,
    obsolete = {
        "clear": "设置退场请直接输入空立绘",
        "none": "设置退场请直接输入空立绘",
        "animationFlag": "保留参数",
    }
)]
pub struct ChangeFigureSentence {
    #[sentence(content, resource = figure_resource_of)]
    pub figure: Option<String>,
    #[sentence(variant = {
        "left": Left,
        "left13": Left13,
        "left14": Left14,
        "right": Right,
        "right13": Right13,
        "right14": Right14,
    })]
    pub side: FigureSide,
    pub id: Option<String>,
    // 图像立绘
    #[sentence(rename = "mouthOpen", resource = Figure)]
    pub mouth_open: Option<String>,
    #[sentence(rename = "mouthHalfOpen", resource = Figure)]
    pub mouth_half_open: Option<String>,
    #[sentence(rename = "mouthClose", resource = Figure)]
    pub mouth_close: Option<String>,
    #[sentence(rename = "eyesOpen", resource = Figure)]
    pub eyes_open: Option<String>,
    #[sentence(rename = "eyesClose", resource = Figure)]
    pub eyes_close: Option<String>,
    // Live2D / Spine 立绘
    pub skin: Option<String>,
    pub motion: Option<String>,
    pub expression: Option<String>,
    pub bounds: Option<Live2dBounds>,
    pub blink: Option<Live2dBlink>,
    pub focus: Option<Live2dFocus>,
    // 效果
    pub transform: Option<Transform>,
    #[sentence(resource = animation_resource_of)]
    pub enter: Option<String>,
    #[sentence(resource = animation_resource_of)]
    pub exit: Option<String>,
    #[sentence(default)]
    pub ease: Ease,
    #[sentence(rename = "zIndex")]
    pub z_index: Option<u8>,
    // 控制
    pub duration: Option<u32>,
    #[sentence(rename = "enterDuration", require = ["enter"])]
    pub enter_duration: Option<u32>,
    #[sentence(rename = "exitDuration", require = ["exit"])]
    pub exit_duration: Option<u32>,
    #[sentence(forward, variant = { "continue": Continue, "next": Next })]
    pub forward: Forward,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

impl ChangeFigureSentence {
    pub fn get_id(&self) -> FigureId {
        match &self.id {
            Some(id) => FigureId::Id(id.to_string()),
            None => self.side.into(),
        }
    }
}

/// 背景音乐语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "bgm",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct BgmSentence {
    #[sentence(content, resource = Bgm)]
    pub bgm: Option<String>,
    // 效果
    pub volume: Option<u32>,
    pub enter: Option<u32>,
    // 鉴赏
    pub unlockname: Option<String>,
    #[sentence(require = ["unlockname"])]
    pub series: Option<String>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 播放视频语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "playVideo",
    forward = Continue,
    obsolete = {
        "next": "语句自带连续执行效果",
        "continue": "语句自带连续执行效果",
    }
)]
pub struct PlayVideoSentence {
    #[sentence(content, resource = Video)]
    pub video: String,
    // 控制
    #[sentence(rename = "skipOff")]
    pub skip_off: bool,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 效果声音语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "playEffect",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct PlayEffectSentence {
    #[sentence(content, resource = Vocal)]
    pub vocal: Option<String>,
    pub id: Option<String>,
    // 效果
    pub volume: Option<u32>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

// -------- 舞台对象控制 --------

/// 调用动画语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "setAnimation",
    obsolete = {
        "writeDefault": "从 WebGAL v4.6.5 起被 `transformFrom` 参数所取代",
    }
)]
pub struct SetAnimationSentence {
    #[sentence(content, resource = non_null_animation_resource_of)]
    pub animation: String,
    pub target: Option<ObjectId>,
    // 效果
    #[sentence(rename = "transformFrom", default)]
    pub transform_from: TransformFrom,
    // 控制
    pub keep: bool,
    pub parallel: bool,
    #[sentence(forward, variant = { "continue": Continue, "next": Next })]
    pub forward: Forward,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 复杂动画语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "setComplexAnimation",
    obsolete = {
        "writeDefault": "从 WebGAL v4.6.5 起被 `transformFrom` 参数所取代",
    }
)]
pub struct SetComplexAnimationSentence {
    #[sentence(content)]
    pub animation: String,
    pub target: Option<ObjectId>,
    // 效果
    #[sentence(rename = "transformFrom", default)]
    pub transform_from: TransformFrom,
    // 控制
    pub duration: Option<u32>,
    #[sentence(forward, variant = { "continue": Continue, "next": Next })]
    pub forward: Forward,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 单段动画语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "setTransform",
    validate = Self::validate,
    obsolete = {
        "writeDefault": "从 WebGAL v4.6.5 起被 `transformFrom` 参数所取代",
    }
)]
pub struct SetTransformSentence {
    #[sentence(content)]
    pub transform: Transform,
    pub target: Option<ObjectId>,
    // 效果
    #[sentence(rename = "transformFrom", default)]
    pub transform_from: TransformFrom,
    #[sentence(default)]
    pub ease: Ease,
    // 控制
    pub duration: Option<u32>,
    pub keep: bool,
    pub parallel: bool,
    #[sentence(forward, variant = { "continue": Continue, "next": Next })]
    pub forward: Forward,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 多段动画语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "setTempAnimation",
    validate = Self::validate,
    obsolete = {
        "writeDefault": "从 WebGAL v4.6.5 起被 `transformFrom` 参数所取代",
    }
)]
pub struct SetTempAnimationSentence {
    #[sentence(content)]
    pub animation: AnimationList,
    pub target: Option<ObjectId>,
    // 效果
    #[sentence(rename = "transformFrom", default)]
    pub transform_from: TransformFrom,
    // 控制
    pub keep: bool,
    pub parallel: bool,
    #[sentence(forward, variant = { "continue": Continue, "next": Next })]
    pub forward: Forward,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 进出场动画语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "setTransition",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct SetTransitionSentence {
    pub target: Option<ObjectId>,
    #[sentence(resource = animation_resource_of)]
    pub enter: Option<String>,
    #[sentence(resource = animation_resource_of)]
    pub exit: Option<String>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

// -------- 特殊演出 --------

/// 使用特效语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "pixiPerform",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct PixiPerformSentence {
    #[sentence(content)]
    pub effect: String,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 清除特效语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "pixiInit",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct PixiInitSentence {
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 全屏文字语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "intro",
    validate = Self::validate,
    forward = Self::forward_inner,
    obsolete = {
        "next": "控制的演出时序无意义",
        "continue": "语句自带连续执行效果",
    }
)]
pub struct IntroSentence {
    #[sentence(content, serialize_with = display_text, deserialize_with = parse_text)]
    pub content: Vec<String>,
    // 效果
    #[sentence(rename = "fontSize", default)]
    pub font_size: FontSize,
    #[sentence(
        rename = "fontColor",
        serialize_with = Color::fmt_css_rgba,
        deserialize_with = parse_color_css_rgba,
    )]
    pub font_color: Option<Color>,
    #[sentence(
        rename = "backgroundColor",
        serialize_with = Color::fmt_css_rgba,
        deserialize_with = parse_color_css_rgba,
    )]
    pub background_color: Option<Color>,
    #[sentence(rename = "backgroundImage", resource = Background)]
    pub background_image: Option<String>,
    #[sentence(default)]
    pub animation: IntroAnimation,
    // 控制
    #[sentence(rename = "delayTime")]
    pub delay: Option<u32>,
    pub hold: bool,
    #[sentence(rename = "userForward")]
    pub user_forward: bool,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 角落头像语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "miniAvatar",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct MiniAvatarSentence {
    #[sentence(content, resource = Figure)]
    pub avatar: Option<String>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 文本显示语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "setTextbox",
    forward = Wait,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct SetTextboxSentence {
    #[sentence(content, serialize_with = display_show, deserialize_with = parse_show)]
    pub show: bool,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 电影模式语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "filmMode",
    forward = Wait,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct FilmModeSentence {
    #[sentence(content, serialize_with = display_enable, deserialize_with = parse_enable)]
    pub enable: bool,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

// -------- 场景与分支 --------

/// 调用场景语句
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
pub struct CallSceneSentence {
    pub scene: String,
    // 传参
    pub variables: Vec<(String, Expression)>,
    pub write_return_to: Option<String>,
    // 控制
    pub when: Option<Expression>,
}

/// 切换场景语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "changeScene",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct ChangeSceneSentence {
    #[sentence(content, resource = Scene)]
    pub scene: String,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 分支选择语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "choose",
    validate = Self::validate,
    forward = Continue,
    obsolete = {
        "next": "控制的演出时序无意义",
        "continue": "语句自带连续执行效果",
    }
)]
pub struct ChooseSentence {
    #[sentence(
        content,
        serialize_with = display_choices,
        deserialize_with = parse_choices,
        resource = choose_resource_of,
    )]
    pub choices: Vec<Choice>,
    // 控制
    #[sentence(rename = "defaultChoice")]
    pub default_choice: Option<u8>,
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 标签语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "label",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct LabelSentence {
    #[sentence(content)]
    pub label: String,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 跳转标签语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "jumpLabel",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct JumpLabelSentence {
    #[sentence(content)]
    pub label: String,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 场景返回语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "return",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct ReturnSentence {
    #[sentence(content)]
    pub value: Expression,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

// -------- 鉴赏 --------

/// 鉴赏图片语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "unlockCg",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct UnlockCgSentence {
    #[sentence(content, resource = Background)]
    pub image: String,
    // 鉴赏
    pub name: Option<String>,
    #[sentence(require = ["name"])]
    pub series: Option<String>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 鉴赏音乐语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "unlockBgm",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct UnlockBgmSentence {
    #[sentence(content, resource = Bgm)]
    pub bgm: String,
    // 鉴赏
    pub name: Option<String>,
    #[sentence(require = ["name"])]
    pub series: Option<String>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

// -------- 游戏控制 --------

/// 获取输入语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "getUserInput",
    validate = Self::validate,
    forward = Continue,
    obsolete = {
        "next": "控制的演出时序无意义",
        "continue": "语句自带连续执行效果",
    }
)]
pub struct GetUserInputSentence {
    #[sentence(content)]
    pub variable: String,
    // 效果
    pub title: Option<String>,
    #[sentence(rename = "buttonText")]
    pub button_text: Option<String>,
    #[sentence(rename = "defaultValue")]
    pub default_value: Option<String>,
    // 校验
    pub rule: Option<String>,
    #[sentence(rename = "ruleFlag", require = ["rule"])]
    pub rule_flag: Option<String>,
    #[sentence(rename = "ruleText", require = ["rule"])]
    pub rule_text: Option<String>,
    #[sentence(rename = "ruleButtonText", require = ["rule"])]
    pub rule_button_text: Option<String>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
    #[sentence(
        rename = "lintValues",
        default,
        serialize_with = display_lint_values,
        deserialize_with = parse_lint_values,
    )]
    pub lint_values: Vec<String>,
}

/// 设置变量语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "setVar",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct SetVariableSentence {
    #[sentence(
        content,
        serialize_with = display_set_variable,
        deserialize_with = parse_set_variable,
    )]
    pub expression: (String, Expression),
    #[sentence(variant = { "local": Local, "global": Global })]
    pub kind: VariableKind,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 显示变量语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "showVars",
    forward = Wait,
    obsolete = {
        "next": "控制的演出时序无意义",
        "continue": "语句自带连续执行效果",
    }
)]
pub struct ShowVariablesSentence {
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 等待语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "wait",
    forward = Continue,
    obsolete = {
        "next": "控制的演出时序无意义",
        "continue": "语句自带连续执行效果",
    }
)]
pub struct WaitSentence {
    #[sentence(content)]
    pub duration: u32,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 应用样式语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "applyStyle",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct ApplyStyleSentence {
    #[sentence(
        content,
        serialize_with = display_style_applications,
        deserialize_with = parse_style_applications,
    )]
    pub applications: Vec<(String, String)>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 调用 Steam 语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "callSteam",
    forward = Next,
    obsolete = {
        "next": "语句自带同步执行效果",
        "continue": "语句自带同步执行效果",
    }
)]
pub struct CallSteamSentence {
    #[sentence(rename = "achivementId")]
    pub achivement_id: Option<String>,
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

/// 结束游戏语句
#[derive(Debug, Clone, Default, PartialEq, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(
    command = "end",
    forward = Next,
    obsolete = {
        "next": "控制的演出时序无意义",
        "continue": "控制的演出时序无意义",
    }
)]
pub struct EndSentence {
    // 控制
    #[sentence(condition, deserialize_with = parse_expression)]
    pub when: Option<Expression>,
}

// -------- 空白注释 --------

/// 空白注释语句
#[derive(Debug, Clone, Default, PartialEq, Copy, Sentence)]
#[cfg_attr(feature = "serde", derive(Serialize), serde(rename_all = "camelCase"))]
#[sentence(command = "", forward = Next)]
pub struct CommentSentence {} // 单元结构体暂时不可用

// -------- 校验 --------

impl ChangeBackgroundSentence {
    fn validate(&self, primary: &PrimarySentence, errors: &mut Vec<Error>) {
        if let Some(transform) = &self.transform
            && let Err(error) = transform.validate()
            && let Some((index, _)) = primary.get_argument("transform")
        {
            errors.push(Error::ArgumentType(index, error));
        }
    }
}

impl ChangeFigureSentence {
    fn validate(&self, primary: &PrimarySentence, errors: &mut Vec<Error>) {
        if let Some(transform) = &self.transform
            && let Err(error) = transform.validate()
            && let Some((index, _)) = primary.get_argument("transform")
        {
            errors.push(Error::ArgumentType(index, error));
        }

        // 空立绘
        if self.figure.is_none() {
            if self.motion.is_some()
                && let Some((index, _)) = primary.get_argument("motion")
            {
                errors.push(Error::ArgumentMissingDependencies(index, vec!["figure"]));
            }
            if self.expression.is_some()
                && let Some((index, _)) = primary.get_argument("expression")
            {
                errors.push(Error::ArgumentMissingDependencies(index, vec!["figure"]));
            }
        }

        // 立绘类型冲突
        let figure_type_conflict = {
            let is_image = self.mouth_open.is_some()
                || self.mouth_half_open.is_some()
                || self.mouth_close.is_some()
                || self.eyes_open.is_some()
                || self.eyes_close.is_some();
            let is_live2d = self.expression.is_some()
                || self.bounds.is_some()
                || self.blink.is_some()
                || self.focus.is_some();
            let is_spine = self.skin.is_some();
            let is_live2d_or_spine = is_live2d || is_spine || self.motion.is_some();
            (is_image && is_live2d_or_spine) || (is_live2d && is_spine)
        };
        if figure_type_conflict {
            errors.push(Error::ContentType(anyhow::anyhow!(
                "立绘不能同时为图像 / Live2D / Spine"
            )));
        }
    }
}

impl SetTransformSentence {
    fn validate(&self, _primary: &PrimarySentence, errors: &mut Vec<Error>) {
        if let Err(error) = self.transform.validate() {
            errors.push(Error::ContentType(error));
        }
    }
}

impl SetTempAnimationSentence {
    fn validate(&self, _primary: &PrimarySentence, errors: &mut Vec<Error>) {
        if let Err(error) = self.animation.validate() {
            errors.push(Error::ContentType(error));
        }
    }
}

impl IntroSentence {
    fn validate(&self, primary: &PrimarySentence, errors: &mut Vec<Error>) {
        if self.background_color.is_some()
            && self.background_image.is_some()
            && let Some((index, _)) = primary.get_argument("backgroundColor")
        {
            errors.push(Error::ArgumentType(
                index,
                anyhow::anyhow!("`backgroundColor` 与 `backgroundImage` 参数不能同时出现"),
            ));
        }
    }
}

impl ChooseSentence {
    fn validate(&self, primary: &PrimarySentence, errors: &mut Vec<Error>) {
        if let Some(default_choice) = self.default_choice
            && !(1..=self.choices.len()).contains(&(default_choice as usize))
            && let Some((index, _)) = primary.get_argument("defaultChoice")
        {
            errors.push(Error::ArgumentType(
                index,
                anyhow::anyhow!(
                    "`defaultChoice` 参数出界, 其范围是 [1..{})",
                    self.choices.len()
                ),
            ));
        }
    }
}

impl GetUserInputSentence {
    /// 校验用户输入是否正确
    pub fn validate_input(&self, input: &str) -> Option<anyhow::Error> {
        let rule = self.rule.as_ref()?; // 没有 rule 则跳过
        let rule_flag = self.rule_flag.as_deref().unwrap_or("");

        // 将 JavaScript 风格的正则标志转换为 Rust 内联标志
        let flags: String = ['i', 'm', 's']
            .iter()
            .filter(|flag| rule_flag.contains(**flag))
            .collect();

        let pattern = if flags.is_empty() {
            Cow::Borrowed(rule)
        } else {
            Cow::Owned(format!("(?{flags}){rule}"))
        };

        // 编译正则, 若失败则返回错误
        let regex = match Regex::new(&pattern) {
            Ok(v) => v,
            Err(error) => return Some(anyhow::anyhow!("无效的正则表达式: {error}")),
        };

        if regex.is_match(input) {
            None
        } else {
            Some(anyhow::anyhow!("输入值 `{input}` 不符合规则 `{rule}`"))
        }
    }

    fn validate(&self, primary: &PrimarySentence, errors: &mut Vec<Error>) {
        // 校验默认值
        if let Some(value) = &self.default_value
            && let Some(error) = self.validate_input(value)
            && let Some((index, _)) = primary.get_argument("defaultValue")
        {
            errors.push(Error::ArgumentType(
                index,
                anyhow::anyhow!("默认值未通过校验: {error}"),
            ));
        }

        // 校验静态分析代入值
        for (i, value) in self.lint_values.iter().enumerate() {
            if let Some(error) = self.validate_input(value)
                && let Some((index, _)) = primary.get_argument("lintValues")
            {
                errors.push(Error::ArgumentType(
                    index,
                    anyhow::anyhow!("第 {} 个静态分析代入值未通过校验: {error}", i + 1),
                ));
            }
        }
    }
}

// -------- 时序 --------

impl IntroSentence {
    fn forward_inner(&self) -> Forward {
        if !self.hold && !self.user_forward {
            Forward::Continue
        } else {
            Forward::Wait
        }
    }
}

// -------- 普通对话 --------

impl SentenceExt for SaySentence {
    fn command(&self) -> &'static str {
        "say"
    }

    fn forward(&self) -> Forward {
        if self.notend {
            Forward::Continue
        } else {
            Forward::Wait
        }
    }

    fn condition(&self) -> Option<&Expression> {
        self.when.as_ref()
    }

    fn resources(&self) -> Vec<(ResourceKind, Cow<'_, str>)> {
        if let Some(vocal) = &self.vocal {
            vec![(ResourceKind::Vocal, Cow::Borrowed(vocal))]
        } else {
            Vec::default()
        }
    }
}

impl FromPrimary for SaySentence {
    fn from_primary(primary: &PrimarySentence, errors: &mut Vec<Error>) -> Self {
        let PrimarySentence {
            command,
            content,
            arguments,
            ..
        } = primary;

        let (content, mut speaker) = match content {
            Some(content) if *command == "say" => (content, None),
            Some(content) => (content, Some(command.to_string())),
            None => (command, None),
        };
        let content = parse_text_with_token_nornalization(content.trim());

        let mut space_holder = false;
        let mut vocal = None;
        let mut figure = None;
        let mut font_size = None;
        let mut concat = None;
        let mut notend = None;
        let mut when = None;

        for (i, &(name, value)) in arguments.iter().enumerate() {
            match name {
                "speaker" => {
                    if speaker.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    speaker = Some(value.unwrap_or("true").to_string())
                }
                "vocal" => {
                    if vocal.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    vocal = Some(value.unwrap_or("true").to_string());
                }
                "left" | "left13" | "left14" | "center" | "right" | "right13" | "right14" => {
                    if figure.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                    }
                    figure = Some(FigureId::Side(name.parse().unwrap()));
                }
                "figureId" => {
                    if let Some(figure) = &figure {
                        errors.push(Error::ArgumentRepeated(i));
                        if figure.is_side() {
                            continue;
                        }
                    }
                    figure = Some(FigureId::Id(value.unwrap_or("true").to_string()))
                }
                "fontSize" => {
                    if font_size.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    font_size = Some(value.unwrap_or("true").parse::<FontSize>().unwrap_or_else(
                        |error| {
                            errors.push(Error::ArgumentType(i, error.into()));
                            FontSize::default()
                        },
                    ));
                }
                "concat" => {
                    if concat.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    concat = Some(!matches!(value, Some("") | Some("false") | Some("0")));
                }
                "notend" => {
                    if notend.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    notend = Some(!matches!(value, Some("") | Some("false") | Some("0")));
                }
                "when" => {
                    if when.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    when = Some(
                        value
                            .unwrap_or("true")
                            .parse::<Expression>()
                            .unwrap_or_else(|error| {
                                errors.push(Error::ArgumentType(i, error.into()));
                                Expression::default()
                            }),
                    );
                }
                "next" | "continue" => {
                    errors.push(Error::ArgumentObsolete(i, "控制的演出时序无意义"));
                }
                "sayPlaceHolder" => {
                    if space_holder {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    space_holder = true;
                }
                _ => {
                    if vocal.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    vocal = Some(name.to_string());
                }
            }
        }

        Self {
            content,
            speaker,
            vocal,
            figure,
            font_size: font_size.unwrap_or_default(),
            concat: concat.unwrap_or(false),
            notend: notend.unwrap_or(false),
            when,
        }
    }
}

impl fmt::Display for SaySentence {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self {
            content,
            speaker,
            vocal,
            figure,
            font_size,
            concat,
            notend,
            when,
        } = self;
        let mut need_space_holder = true;

        if let Some(speaker) = speaker {
            need_space_holder = false;
            write!(f, "{speaker}:")?;
        }
        need_space_holder &= content.is_empty();
        display_text(content, f)?;

        if let Some(vocal) = vocal {
            need_space_holder = false;
            display_vocal(vocal, f)?;
        }
        if let Some(figure) = figure {
            need_space_holder = false;
            match figure {
                FigureId::Id(id) => write!(f, " -figureId={id}")?,
                &FigureId::Side(side) => write!(f, " -{side}")?,
            }
        }
        if *font_size != FontSize::default() {
            need_space_holder = false;
            write!(f, " -fontSize={font_size}")?;
        }
        if *concat {
            need_space_holder = false;
            f.write_str(" -concat")?;
        }
        if *notend {
            need_space_holder = false;
            f.write_str(" -notend")?;
        }
        if let Some(when) = when {
            need_space_holder = false;
            write!(f, " -when={when}")?;
        }

        if need_space_holder {
            f.write_str(" -sayPlaceHolder")?;
        }
        f.write_char(';')
    }
}

pub fn is_implicit_vocal_argument(name: &str) -> bool {
    !matches!(
        name,
        "speaker"
            | "vocal"
            | "left"
            | "left13"
            | "left14"
            | "center"
            | "right"
            | "right13"
            | "right14"
            | "figureId"
            | "fontSize"
            | "next"
            | "continue"
            | "concat"
            | "notend"
            | "when"
    )
}

// -------- 调用场景 --------

impl SentenceExt for CallSceneSentence {
    fn command(&self) -> &'static str {
        "callScene"
    }

    fn forward(&self) -> Forward {
        Forward::Next
    }

    fn condition(&self) -> Option<&Expression> {
        self.when.as_ref()
    }

    fn resources(&self) -> Vec<(ResourceKind, Cow<'_, str>)> {
        vec![(ResourceKind::Scene, Cow::Borrowed(&self.scene))]
    }
}

impl FromPrimary for CallSceneSentence {
    fn from_primary(primary: &PrimarySentence, errors: &mut Vec<Error>) -> Self {
        let PrimarySentence {
            content, arguments, ..
        } = primary;

        let mut variables: Vec<(String, Expression)> = Vec::new();
        let mut write_return_to = None;
        let mut when = None;

        for (i, &(name, value)) in arguments.iter().enumerate() {
            match name {
                "writeReturnTo" => {
                    if write_return_to.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    write_return_to = Some(value.unwrap_or("true").to_string());
                }
                "when" => {
                    if when.is_some() {
                        errors.push(Error::ArgumentRepeated(i));
                        continue;
                    }
                    when = Some(
                        value
                            .unwrap_or("true")
                            .parse::<Expression>()
                            .unwrap_or_else(|error| {
                                errors.push(Error::ArgumentType(i, error.into()));
                                Expression::default()
                            }),
                    );
                }
                "next" | "continue" => {
                    errors.push(Error::ArgumentObsolete(i, "语句自带同步执行效果"));
                }
                _ => {
                    match variables.binary_search_by(|(existing, _)| existing.as_str().cmp(name)) {
                        Ok(_) => errors.push(Error::ArgumentRepeated(i)),
                        Err(position) => {
                            let value = value.unwrap_or("true");
                            let expression = value.parse::<Expression>().unwrap_or_else(|error| {
                                errors.push(Error::ArgumentType(i, error.into()));
                                Expression::default()
                            });
                            variables.insert(position, (name.to_string(), expression));
                        }
                    }
                }
            }
        }

        Self {
            scene: content.unwrap_or("").to_string(),
            variables,
            write_return_to,
            when,
        }
    }
}

impl fmt::Display for CallSceneSentence {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self {
            scene,
            variables,
            write_return_to,
            when,
        } = self;
        write!(f, "callScene:{scene}")?;

        for (name, value) in variables {
            write!(f, " -{name}={value}")?;
        }
        if let Some(write_return_to) = write_return_to {
            write!(f, " -writeReturnTo={write_return_to}")?;
        }
        if let Some(when) = when {
            write!(f, " -when={when}")?;
        }
        f.write_char(';')
    }
}

pub fn is_call_scene_variable_argument(name: &str) -> bool {
    !matches!(name, "writeReturnTo" | "when")
}

// -------- 序列化与反序列化 --------

fn display_vocal(vocal: &str, f: &mut fmt::Formatter) -> fmt::Result {
    if is_implicit_vocal_argument(vocal) {
        write!(f, " -{vocal}")
    } else {
        write!(f, " -vocal={vocal}")
    }
}

fn parse_text(text: &str) -> (Vec<String>, Option<anyhow::Error>) {
    (
        if text.is_empty() {
            Vec::default()
        } else {
            text.split('|').map(str::to_string).collect()
        },
        None,
    )
}

fn parse_text_with_token_nornalization(text: &str) -> Vec<String> {
    if text.is_empty() {
        Vec::default()
    } else {
        text.split('|')
            .map(|text| TokenList::from_str(text).to_string())
            .collect()
    }
}

fn display_text(text: &[String], f: &mut fmt::Formatter) -> fmt::Result {
    write_joined(f, text.iter(), "|")
}

fn parse_expression(expression: &str) -> (Expression, Option<anyhow::Error>) {
    match Expression::from_str(expression) {
        Ok(expression) => (expression.simplify(), None),
        Err(error) => (Expression::default(), Some(error.into())),
    }
}

fn parse_color_css_rgba(s: &str) -> (Color, Option<anyhow::Error>) {
    match Color::from_str_rgba(s) {
        Some(color) => (color, None),
        None => (
            Color::default(),
            Some(anyhow::anyhow!(concat!(
                "颜色应为 `rgba(R,G,B,A)` 的格式, ",
                "颜色在 [0..256) 间, 透明度在 [0,1] 间"
            ))),
        ),
    }
}

fn parse_show(state: &str) -> (bool, Option<anyhow::Error>) {
    (state != "hide", None)
}

fn display_show(show: &bool, f: &mut fmt::Formatter) -> fmt::Result {
    f.write_str(if *show { "show" } else { "hide" })
}

fn parse_enable(state: &str) -> (bool, Option<anyhow::Error>) {
    (!state.is_empty() && state != "none", None)
}

fn display_enable(enable: &bool, f: &mut fmt::Formatter) -> fmt::Result {
    f.write_str(if *enable { "enable" } else { "none" })
}

fn parse_choices(choices: &str) -> (Vec<Choice>, Option<anyhow::Error>) {
    let mut error = None;
    let choices = ChoiceSplit::new(choices)
        .filter_map(|choice| match Choice::try_from(choice) {
            Ok(choice) => Some(choice),
            Err(parse_error) => {
                error.get_or_insert_with(|| {
                    anyhow::anyhow!("分支选项表达式解析失败: {parse_error}")
                });
                None
            }
        })
        .collect();
    (choices, error)
}

fn display_choices(choices: &[Choice], f: &mut fmt::Formatter) -> fmt::Result {
    write_joined(f, choices.iter(), "|")
}

fn parse_lint_values(values: &str) -> (Vec<String>, Option<anyhow::Error>) {
    match serde_json::from_str(values) {
        Ok(values) => (values, None),
        Err(error) => (Vec::default(), Some(error.into())),
    }
}

fn display_lint_values(values: &[String], f: &mut fmt::Formatter) -> fmt::Result {
    write!(f, "{values:?}")
}

fn parse_set_variable(expression: &str) -> ((String, Expression), Option<anyhow::Error>) {
    let (variable, expression) = match expression.split_once('=') {
        Some(v) => v,
        None => {
            return (
                Default::default(),
                Some(anyhow::anyhow!(
                    "变量设置语句应为 `variable=expression` 的格式"
                )),
            );
        }
    };
    match Expression::from_str(expression) {
        Ok(expression) => ((variable.to_string(), expression.simplify()), None),
        Err(error) => (
            (variable.to_string(), Expression::invalid()),
            Some(error.into()),
        ),
    }
}

fn display_set_variable(
    (variable, expression): &(String, Expression),
    f: &mut fmt::Formatter,
) -> fmt::Result {
    write!(f, "{variable}={expression}")
}

fn parse_style_applications(applications: &str) -> (Vec<(String, String)>, Option<anyhow::Error>) {
    if applications.is_empty() {
        return (Vec::default(), Some(anyhow::anyhow!("没有任何样式")));
    }
    let mut miss_current = false;
    let applications = applications
        .split(',')
        .map(|application| {
            let (previous, current) = application.split_once("->").unwrap_or_else(|| {
                miss_current = true;
                (application, "")
            });
            (previous.trim().to_string(), current.trim().to_string())
        })
        .collect();
    (
        applications,
        miss_current.then(|| anyhow::anyhow!("选项缺少新样式, 请考虑使用空字符串占位")),
    )
}

fn display_style_applications(
    appliactions: &[(String, String)],
    f: &mut fmt::Formatter,
) -> fmt::Result {
    write_joined_with(f, appliactions.iter(), ",", |(previous, current), f| {
        write!(f, "{previous}->{current}")
    })
}

// -------- 关联参数 --------

fn animation_resource_of<'a>(
    animation: &'a Option<String>,
    resources: &mut Vec<(ResourceKind, Cow<'a, str>)>,
) {
    if let Some(animation) = animation {
        non_null_animation_resource_of(animation, resources);
    }
}

fn non_null_animation_resource_of(
    animation: &String,
    resources: &mut Vec<(ResourceKind, Cow<'_, str>)>,
) {
    resources.push((
        ResourceKind::Animation,
        Cow::Owned(format!("{animation}.json")),
    ));
}

fn figure_resource_of<'a>(
    figure: &'a Option<String>,
    resources: &mut Vec<(ResourceKind, Cow<'a, str>)>,
) {
    if let Some(figure) = figure {
        let (_, path) = FigureKind::from_path(figure);
        resources.push((ResourceKind::Figure, Cow::Borrowed(path)));
    }
}

fn choose_resource_of<'a>(
    choices: &'a [Choice],
    resources: &mut Vec<(ResourceKind, Cow<'a, str>)>,
) {
    resources.extend(
        choices
            .iter()
            .filter_map(|choice| choice.target.as_ref())
            .filter(|target| target.ends_with(".txt"))
            .map(|target| (ResourceKind::Scene, Cow::Borrowed(target.as_str()))),
    );
}

#[cfg(test)]
mod tests {
    // This module is partially generated by AI.

    use crate::{sentence::Sentence, util::split_once_escaped};

    use super::*;

    /// 解析表达式辅助函数
    fn expr(source: &str) -> Expression {
        Expression::from_str(source).unwrap()
    }

    /// 覆盖主要语句类型与格式归一化的合成场景, 左右两侧逐行对照。
    const ROUNDTRIP_ORIGINAL: &str = "\
; # roundtrip sample
; synthetic scene used by the formatter regression test
; -------- scene/start.txt --------
bgm:bgm/theme.flac -volume=60;
changeBg:bg/room.png -transform={\"position\":{\"x\":200,\"y\":-200},\"scale\":{\"x\":1.2,\"y\":1.2},\"brightness\":0.64,\"bloom\":1,\"bloomBrightness\":0.85,\"bloomBlur\":2} -next;
changeFigure:figure/alice/model.json -right -id=alice -transform={\"position\":{\"x\":-150,\"y\":20},\"scale\":{\"x\":1.1,\"y\":1.1},\"blur\":1,\"brightness\":0.8,\"bloom\":0.5,\"bevel\":0.556,\"bevelThickness\":11,\"bevelRotation\":30} -motion=smile -expression=happy -next;
Alice:欢迎来到示例场景。|这里只有合成文本。 -figureId=alice;
:窗外的雨声渐渐停了。;
wait:600;
changeFigure:figure/bob/model.json -left -id=bob -motion=sad -next;
Bob:这只是格式化测试。 -vocal=vocal/bob/001.wav -figureId=bob;
:;
setTransform:{\"position\":{\"x\":0},\"bloom\":1} -target=alice -duration=300 -next;
wait:200; 行尾注释
pixiPerform:rain;
intro:示例标题|副标题 -fontSize=medium -backgroundColor=rgba(0, 0, 0, 1) -fontColor=rgba(255, 255, 255, 1) -animation=fadeIn -delayTime=1600 -hold;
callScene:scene/chapter_01.txt -writeReturnTo=result -hp=100;
:;
playVideo:video/opening.mp4 -skipOff;
playEffect:vocal/alice/002.wav -id=alice -volume=80;
setAnimation:shake -target=alice -parallel -next;
setComplexAnimation:softOff -target=bg-main -duration=500 -next;
setTempAnimation:[{\"alpha\":0.5,\"duration\":0},{\"alpha\":1,\"duration\":200}] -target=bg-main -next;
setTransition: -target=bg-main -enter=enter -exit=exit;
pixiInit:;
miniAvatar:figure/alice/avatar.png;
setTextbox:on;
filmMode:on;
label:loop;
choose:继续:scene/chapter_02.txt|结束:scene/end.txt -defaultChoice=1;
jumpLabel:loop -when=score<3;
setVar:score=0;
setVar:score=score+1 -global;
setVar:score=score-1 -local;
showVars;
unlockCg:cg/01.png -name=第一张 CG -series=画廊;
unlockBgm:bgm/theme.flac -name=主题曲 -series=原声;
getUserInput:player_name -title=你的名字 -buttonText=确定 -defaultValue=Bob;
applyStyle:TextBox_main->TextBox_main_alt,Choose_item->Choose_item_alt;
return:true -when=result;
changeScene:scene/ending.txt;
;
; -------- scene/ending.txt --------
:
:结束。;
;
";

    /// 对应的格式化输出, 归一化规则见各语句的 `Display` 实现。
    const ROUNDTRIP_EXPECTED: &str = "\
; # roundtrip sample
; synthetic scene used by the formatter regression test
; -------- scene/start.txt --------
bgm:bgm/theme.flac -volume=60;
changeBg:bg/room.png -transform={\"position\":{\"x\":200,\"y\":-200},\"scale\":{\"x\":1.2,\"y\":1.2},\"brightness\":0.64,\"bloom\":1.0,\"bloomBrightness\":0.85,\"bloomBlur\":2} -next;
changeFigure:figure/alice/model.json -right -id=alice -motion=smile -expression=happy -transform={\"position\":{\"x\":-150,\"y\":20},\"scale\":{\"x\":1.1,\"y\":1.1},\"blur\":1,\"brightness\":0.8,\"bloom\":0.5,\"bevel\":0.556,\"bevelThickness\":11,\"bevelRotation\":30.0} -next;
Alice:欢迎来到示例场景。|这里只有合成文本。 -figureId=alice;
:窗外的雨声渐渐停了。;
wait:600;
changeFigure:figure/bob/model.json -left -id=bob -motion=sad -next;
Bob:这只是格式化测试。 -vocal/bob/001.wav -figureId=bob;
:;
setTransform:{\"position\":{\"x\":0},\"bloom\":1.0} -target=alice -duration=300 -next;
wait:200; 行尾注释
pixiPerform:rain;
intro:示例标题|副标题 -fontSize=medium -fontColor=rgba(255, 255, 255, 1) -backgroundColor=rgba(0, 0, 0, 1) -delayTime=1600 -hold;
callScene:scene/chapter_01.txt -hp=100 -writeReturnTo=result;
:;
playVideo:video/opening.mp4 -skipOff;
playEffect:vocal/alice/002.wav -id=alice -volume=80;
setAnimation:shake -target=alice -parallel -next;
setComplexAnimation:softOff -target=bg-main -duration=500 -next;
setTempAnimation:[{\"duration\":0,\"alpha\":0.5},{\"duration\":200,\"alpha\":1.0}] -target=bg-main -next;
setTransition: -target=bg-main -enter=enter -exit=exit;
pixiInit;
miniAvatar:figure/alice/avatar.png;
setTextbox:show;
filmMode:enable;
label:loop;
choose:继续:scene/chapter_02.txt|结束:scene/end.txt -defaultChoice=1;
jumpLabel:loop -when=score<3;
setVar:score=0;
setVar:score=score+1 -global;
setVar:score=score-1 -local;
showVars;
unlockCg:cg/01.png -name=第一张 CG -series=画廊;
unlockBgm:bgm/theme.flac -name=主题曲 -series=原声;
getUserInput:player_name -title=你的名字 -buttonText=确定 -defaultValue=Bob;
applyStyle:TextBox_main->TextBox_main_alt,Choose_item->Choose_item_alt;
return:true -when=result;
changeScene:scene/ending.txt;
;
; -------- scene/ending.txt --------
:;
:结束。;
;
";

    #[test]
    fn roundtrip() {
        let (original, expected) = (ROUNDTRIP_ORIGINAL, ROUNDTRIP_EXPECTED);
        // 两侧行数必须一致: `zip` 在长度不等时会静默截断, 少比较末尾几行也不会报错。
        assert_eq!(original.lines().count(), expected.lines().count());
        for (i, (original, expected)) in original.lines().zip(expected.lines()).enumerate() {
            let sentence = Sentence::from_str(original)
                .ok()
                .unwrap_or_else(|_| panic!("parse failed: {}", i + 1));
            let comment = split_once_escaped(original, ';')
                .unwrap_or_default()
                .1
                .trim();
            let display = format!("{sentence}{}", format!(" {comment}").trim_end());
            assert_eq!(display, expected, "display differ: {}", i + 1);
        }
    }

    // -------- say --------

    #[test]
    fn say_basic_content_only() {
        let s = "Just some content;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Say(say) => {
                assert_eq!(say.content, vec!["Just some content".to_string()]);
                assert_eq!(say.speaker, None);
                assert_eq!(say.to_string(), s);
            }
            _ => panic!("expected SaySentence"),
        }
    }

    #[test]
    fn say_sentence_with_speaker_and_multiline() {
        let original = "Alice:Hello|Welcome|Bye;";
        let output = Sentence::from_str(original);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Say(say) => {
                assert_eq!(say.speaker, Some("Alice".to_string()));
                assert_eq!(
                    say.content,
                    vec![
                        "Hello".to_string(),
                        "Welcome".to_string(),
                        "Bye".to_string()
                    ]
                );
                assert_eq!(say.to_string(), original);
            }
            _ => panic!("期望 SaySentence"),
        }
    }

    #[test]
    fn say_speaker_via_colon() {
        // 有 `speaker` 时, 格式为 `speaker:content`
        let s = "Tom:Hello;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Say(say) => {
                assert_eq!(say.content, vec!["Hello".to_string()]);
                assert_eq!(say.speaker, Some("Tom".to_string()));
                assert_eq!(say.to_string(), s);
            }
            _ => panic!(),
        }

        // 空说话人 (只有冒号)
        let s2 = ":;";
        let output2 = Sentence::from_str(s2);
        assert!(output2.errors.is_empty());
        match output2.sentence {
            Sentence::Say(say) => {
                assert!(say.content.is_empty());
                assert_eq!(say.speaker, Some("".to_string()));
                assert_eq!(say.to_string(), s2);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn say_speaker_via_explicit_parameter() {
        let s = "content -speaker=Tracy;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Say(say) => {
                assert_eq!(say.content, vec!["content".to_string()]);
                assert_eq!(say.speaker, Some("Tracy".to_string()));
                assert_eq!(say.to_string(), "Tracy:content;"); // 按语法糖序列化
            }
            _ => panic!(),
        }
    }

    #[test]
    fn say_trailing_space_in_command() {
        // 命令尾部空格: 整个 `contentWithSpace ` 作为 command
        let s = "contentWithSpace ;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Say(say) => {
                assert_eq!(say.content, vec!["contentWithSpace".to_string()]);
                assert_eq!(say.speaker, None);
                assert_eq!(say.to_string(), "contentWithSpace;");
            }
            _ => panic!(),
        }
    }

    #[test]
    fn say_vocal_unrecognized() {
        // 未识别的参数名直接作为 vocal (不带等号)
        let s = "Hello -voice;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Say(say) => {
                assert_eq!(say.content, vec!["Hello".to_string()]);
                assert_eq!(say.vocal, Some("voice".to_string()));
                assert_eq!(say.to_string(), s);
            }
            _ => panic!(),
        }
    }

    #[test]
    fn say_vocal_collision_with_keyword() {
        // vocal 值与保留字冲突时, 序列化应使用 `-vocal=value`
        let s = "Hello -vocal=speaker;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Say(say) => {
                assert_eq!(say.vocal, Some("speaker".to_string()));
                assert_eq!(say.to_string(), "Hello -vocal=speaker;");
            }
            _ => panic!(),
        }
    }

    #[test]
    fn say_placeholder() {
        // 完全空的对话 (无内容, 无参数) 应解析为默认 SaySentence
        let s = " -sayPlaceHolder;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        assert_eq!(output.sentence, Sentence::Say(Default::default()));
        // 序列化应产生相同的占位符
        assert_eq!(output.sentence.to_string(), s);
    }

    #[test]
    fn say_token_formatting() {
        // 测试 TokenList 格式化对 Say 内容的影响
        // 输入样式参数顺序被打乱, 输出按参数名排序
        let s = ":Text [test](style=z:1\\;a:2\\;m:3);";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Say(say) => {
                // 期望反序列化后内容被格式化 (参数排序)
                // 注意 TokenList 会将参数按名称排序, 并统一空格
                let expected = "Text [test](style=a:2\\;m:3\\;z:1)";
                assert_eq!(say.content, vec![expected.to_string()]);
                // 序列化后应等于格式化后的内容
                assert_eq!(say.to_string(), format!(":{expected};"));
            }
            _ => panic!("期望 SaySentence"),
        }

        // 测试样式组排序 (组名排序)
        let s2 = ":Text [test](z=0\\; a=1\\; m=2);";
        let output2 = Sentence::from_str(s2);
        assert!(output2.errors.is_empty());
        match output2.sentence {
            Sentence::Say(say) => {
                // 样式组按名称排序: a, m, z
                let expected = "Text [test](a=1:\\; m=2:\\; z=0:)";
                assert_eq!(say.content, vec![expected.to_string()]);
                assert_eq!(say.to_string(), format!(":{expected};"));
            }
            _ => panic!("期望 SaySentence"),
        }

        // 测试注音与样式混合 (样式组在前, ruby 在后)
        let s3 = ":Text [test](style=color:red\\; ruby=ふり);";
        let output3 = Sentence::from_str(s3);
        assert!(output3.errors.is_empty());
        match output3.sentence {
            Sentence::Say(say) => {
                // 格式化后 ruby 会移到样式组之后
                let expected = "Text [test](style=color:red\\; ruby=ふり)";
                assert_eq!(say.content, vec![expected.to_string()]);
                assert_eq!(say.to_string(), format!(":{expected};"));
            }
            _ => panic!("期望 SaySentence"),
        }

        // 测试多个片段, 每个片段独立格式化
        let s4 = ":First [part](z=1\\;a=2)|Second [part](style=color:red\\; ruby=xx);";
        let output4 = Sentence::from_str(s4);
        assert!(output4.errors.is_empty());
        match output4.sentence {
            Sentence::Say(say) => {
                let expected = vec![
                    "First [part](a=2:\\; z=1:)".to_string(),
                    "Second [part](style=color:red\\; ruby=xx)".to_string(),
                ];
                assert_eq!(say.content, expected);
                // 序列化后的完整字符串
                let serialized =
                    ":First [part](a=2:\\; z=1:)|Second [part](style=color:red\\; ruby=xx);"
                        .to_string();
                assert_eq!(say.to_string(), serialized);
            }
            _ => panic!("期望 SaySentence"),
        }

        // 测试多余空格被规范化
        let s5 = ":Text [test]( style = color : red  );";
        let output5 = Sentence::from_str(s5);
        assert!(output5.errors.is_empty());
        match output5.sentence {
            Sentence::Say(say) => {
                // 格式化后空格被统一, 参数排序
                let expected = "Text [test](style=color:red)";
                assert_eq!(say.content, vec![expected.to_string()]);
                assert_eq!(say.to_string(), format!(":{expected};"));
            }
            _ => panic!("期望 SaySentence"),
        }
    }

    // -------- parse --------

    #[test]
    fn choose_sentence_multiple_options() {
        // 多个选项 (无控制条件)
        let original = "choose:Option A:scene_a|Option B:scene_b|Option C:scene_c;";
        let output = Sentence::from_str(original);
        assert!(output.errors.is_empty(), "解析出错: {:?}", output.errors);
        match output.sentence {
            Sentence::Choose(choose) => {
                let expected = vec![
                    Choice {
                        prompt: "Option A".to_string(),
                        target: Some("scene_a".to_string()),
                        ..Default::default()
                    },
                    Choice {
                        prompt: "Option B".to_string(),
                        target: Some("scene_b".to_string()),
                        ..Default::default()
                    },
                    Choice {
                        prompt: "Option C".to_string(),
                        target: Some("scene_c".to_string()),
                        ..Default::default()
                    },
                ];
                assert_eq!(choose.choices, expected);
                let serialized = choose.to_string();
                assert_eq!(serialized, original, "序列化后应与原字符串一致");
            }
            _ => panic!("期望 ChooseSentence"),
        }
    }

    #[test]
    fn choose_with_conditions() {
        // 带条件选项
        let s = "choose:(show)[enable]->go:scene_a|(hide)[disabled]->stay:scene_b;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty());
        match output.sentence {
            Sentence::Choose(choose) => {
                assert_eq!(choose.choices.len(), 2);
                let c1 = &choose.choices[0];
                assert_eq!(c1.show, Some(expr("show")));
                assert_eq!(c1.enable, Some(expr("enable")));
                assert_eq!(c1.prompt, "go");
                assert_eq!(c1.target, Some("scene_a".to_string()));
                let c2 = &choose.choices[1];
                assert_eq!(c2.show, Some(expr("hide")));
                assert_eq!(c2.enable, Some(expr("disabled")));
                assert_eq!(c2.prompt, "stay");
                assert_eq!(c2.target, Some("scene_b".to_string()));
                let serialized = choose.to_string();
                assert_eq!(serialized, s);
            }
            _ => panic!("期望 ChooseSentence"),
        }
    }

    #[test]
    fn change_bg_content_handling() {
        let cases = vec![
            ("changeBg;", None),
            ("changeBg:;", None),
            ("changeBg:none;", None),
            ("changeBg:bg.png;", Some("bg.png".to_string())),
        ];
        for (input, expected) in cases {
            let output = Sentence::from_str(input);
            assert!(output.errors.is_empty());
            match output.sentence {
                Sentence::ChangeBackground(bg) => assert_eq!(bg.background, expected),
                _ => panic!("expected ChangeBg for {input}"),
            }
        }
    }

    #[test]
    fn change_bg_display_handling() {
        let bg_none = ChangeBackgroundSentence::default();
        assert_eq!(bg_none.to_string(), "changeBg:;");

        let bg_some = ChangeBackgroundSentence {
            background: Some("bg.png".to_string()),
            ..Default::default()
        };
        assert_eq!(bg_some.to_string(), "changeBg:bg.png;");
    }

    // -------- call scene --------

    #[test]
    fn call_scene_basic() {
        for (s, scene) in [("callScene:1.txt;", "1.txt"), ("callScene:;", "")] {
            let output = Sentence::from_str(s);
            assert!(output.errors.is_empty(), "解析出错: {:?}", output.errors);
            match output.sentence {
                Sentence::CallScene(call) => {
                    assert_eq!(call.scene, scene);
                    assert!(call.variables.is_empty());
                    assert_eq!(call.write_return_to, None);
                    assert_eq!(call.when, None);
                    assert_eq!(call.to_string(), s);
                }
                _ => panic!("期望 CallSceneSentence"),
            }
        }
    }

    #[test]
    fn call_scene_variables() {
        // 未识别参数收集为局部变量传参并去重, 序列化按名称排序; 无值参数按 `true` 处理
        let s = r#"callScene:2.txt -z=1 -name="小明" -fast -hp=100;"#;
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty(), "解析出错: {:?}", output.errors);
        match output.sentence {
            Sentence::CallScene(call) => {
                assert_eq!(
                    call.variables,
                    vec![
                        ("fast".to_string(), expr("true")),
                        ("hp".to_string(), expr("100")),
                        ("name".to_string(), expr(r#""小明""#)),
                        ("z".to_string(), expr("1")),
                    ]
                );
                assert_eq!(
                    call.to_string(),
                    r#"callScene:2.txt -fast=true -hp=100 -name="小明" -z=1;"#
                );
            }
            _ => panic!("期望 CallSceneSentence"),
        }
    }

    #[test]
    fn call_scene_with_return_and_condition() {
        let s = "callScene:3.txt -writeReturnTo=result -when=hp>0;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty(), "解析出错: {:?}", output.errors);
        match output.sentence {
            Sentence::CallScene(call) => {
                assert_eq!(call.write_return_to, Some("result".to_string()));
                assert_eq!(call.when, Some(expr("hp>0")));
                assert_eq!(call.to_string(), s);
            }
            _ => panic!("期望 CallSceneSentence"),
        }
    }

    #[test]
    fn call_scene_invalid_variable_expression() {
        // 表达式解析失败的传参记录错误, 并保留无效表达式占位符
        let s = "callScene:1.txt -hp=(;";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert!(
            output
                .errors
                .iter()
                .any(|e| matches!(e, Error::ArgumentType(_, _)))
        );
        match output.sentence {
            Sentence::CallScene(call) => {
                assert_eq!(
                    call.variables,
                    vec![("hp".to_string(), Expression::default())]
                );
            }
            _ => panic!("期望 CallSceneSentence"),
        }
    }

    #[test]
    fn set_variable_invalid_expression_is_not_number() {
        let output = Sentence::from_str("setVar:value=([1,2,3,4]);");
        assert!(!output.errors.is_empty());
        match output.sentence {
            Sentence::SetVariable(set_variable) => {
                assert_eq!(
                    set_variable
                        .expression
                        .1
                        .infer_type(&expression::EmptyTypeContext),
                    None
                );
            }
            _ => panic!("期望 SetVariableSentence"),
        }
    }

    #[test]
    fn call_scene_repeated_arguments() {
        // 重复的参数记录错误并保留首次出现; 变量重名同样去重
        let s =
            "callScene:1.txt -writeReturnTo=a -writeReturnTo=b -when=true -when=false -hp=1 -hp=2;";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert_eq!(
            output
                .errors
                .iter()
                .filter(|e| matches!(e, Error::ArgumentRepeated(_)))
                .count(),
            3
        );
        match output.sentence {
            Sentence::CallScene(call) => {
                assert_eq!(call.write_return_to, Some("a".to_string()));
                assert_eq!(call.when, Some(expr("true")));
                assert_eq!(call.variables, vec![("hp".to_string(), expr("1"))]);
            }
            _ => panic!("期望 CallSceneSentence"),
        }
    }

    #[test]
    fn call_scene_obsolete_arguments() {
        for s in ["callScene:1.txt -next;", "callScene:1.txt -continue;"] {
            let output = Sentence::from_str(s);
            assert!(!output.errors.is_empty());
            assert!(
                output
                    .errors
                    .iter()
                    .any(|e| matches!(e, Error::ArgumentObsolete(_, _))),
                "应记录弃用错误: {s}"
            );
        }
    }

    // -------- require --------

    #[test]
    fn require_series_needs_unlockname() {
        // changeBg 语句中 series 依赖 unlockname
        let s = "changeBg:bg.png -series=summer;";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert!(
            output
                .errors
                .iter()
                .any(|e| matches!(e, Error::ArgumentMissingDependencies(_, _)))
        );
        // 正确使用时无错误
        let s_ok = "changeBg:bg.png -unlockname=pic -series=summer;";
        let output_ok = Sentence::from_str(s_ok);
        assert!(output_ok.errors.is_empty());
    }

    #[test]
    fn require_enter_duration_needs_enter() {
        // enterDuration 依赖 enter
        let s = "changeBg:bg.png -enterDuration=500;";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert!(
            output
                .errors
                .iter()
                .any(|e| matches!(e, Error::ArgumentMissingDependencies(_, _)))
        );
        // 正确使用
        let s_ok = "changeBg:bg.png -enter=fade -enterDuration=500;";
        let output_ok = Sentence::from_str(s_ok);
        assert!(output_ok.errors.is_empty());
    }

    #[test]
    fn require_rule_flag_needs_rule() {
        // getUserInput 中 ruleFlag 依赖 rule
        let s = "getUserInput:var -ruleFlag=must;";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert!(
            output
                .errors
                .iter()
                .any(|e| matches!(e, Error::ArgumentMissingDependencies(_, _)))
        );
        let s_ok = "getUserInput:var -rule=number -ruleFlag=must;";
        let output_ok = Sentence::from_str(s_ok);
        assert!(output_ok.errors.is_empty());
    }

    // -------- validate --------

    #[test]
    fn validate_transform_checks_alpha() {
        // setTransform 中 transform 的 alpha 越界应产生 ContentType 错误
        let s = "setTransform:{\"alpha\":2.0};";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert!(
            output
                .errors
                .iter()
                .any(|e| matches!(e, Error::ContentType(_)))
        );
    }

    #[test]
    fn validate_choose_default_choice_out_of_range() {
        // choose 语句的 defaultChoice 超出选项数量
        let s = "choose:Option A:scene_a|Option B:scene_b -defaultChoice=3;";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert!(
            output
                .errors
                .iter()
                .any(|e| matches!(e, Error::ArgumentType(_, _)))
        );
    }

    // -------- obsolete --------

    #[test]
    fn obsolete_argument_detection() {
        // changeFigure 中 `-clear` 已弃用
        let s = "changeFigure:model.json -clear;";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert!(
            output
                .errors
                .iter()
                .any(|e| matches!(e, Error::ArgumentObsolete(_, _)))
        );
        // 同样测试 bgm 中的 `-next`
        let s2 = "bgm:music.flac -next;";
        let output2 = Sentence::from_str(s2);
        assert!(!output2.errors.is_empty());
        assert!(
            output2
                .errors
                .iter()
                .any(|e| matches!(e, Error::ArgumentObsolete(_, _)))
        );
    }

    #[test]
    fn get_user_input_validate_default_value_ok() {
        // 匹配规则 (带大小写不敏感标志)
        let s = "getUserInput:name -defaultValue=Tom -rule=^tom$ -ruleFlag=i;";
        let output = Sentence::from_str(s);
        assert!(output.errors.is_empty(), "应有错误: {:?}", output.errors);
    }

    #[test]
    fn get_user_input_validate_default_value_err() {
        // 不匹配规则 (数字规则, 字母输入)
        let s = "getUserInput:age -defaultValue=12a -rule=^\\d+$;";
        let output = Sentence::from_str(s);
        assert!(!output.errors.is_empty());
        assert!(
            output
                .errors
                .iter()
                .any(|e| matches!(e, Error::ArgumentType(_, _)))
        );
    }

    // -------- resources --------

    #[test]
    fn resources_bgm() {
        let bgm = BgmSentence {
            bgm: Some("theme.ogg".to_string()),
            ..Default::default()
        };
        let resources = bgm.resources();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].0, ResourceKind::Bgm);
        assert_eq!(resources[0].1, "theme.ogg");

        let bgm_none = BgmSentence::default();
        assert!(bgm_none.resources().is_empty());
    }

    #[test]
    fn resources_change_figure() {
        let figure = ChangeFigureSentence {
            figure: Some("char.png".to_string()),
            mouth_open: Some("mouth_open.png".to_string()),
            eyes_close: Some("eyes_close.png".to_string()),
            ..Default::default()
        };
        let resources = figure.resources();
        assert_eq!(resources.len(), 3);

        assert_eq!(resources[0].0, ResourceKind::Figure);
        assert_eq!(resources[0].1, "char.png");

        assert_eq!(resources[1].0, ResourceKind::Figure);
        assert_eq!(resources[1].1, "mouth_open.png");

        assert_eq!(resources[2].0, ResourceKind::Figure);
        assert_eq!(resources[2].1, "eyes_close.png");

        let figure_partial = ChangeFigureSentence {
            figure: Some("model.json".to_string()),
            skin: Some("default".to_string()),
            ..Default::default()
        };
        let resources_partial = figure_partial.resources();
        assert_eq!(resources_partial.len(), 1);
        assert_eq!(resources_partial[0].0, ResourceKind::Figure);
        assert_eq!(resources_partial[0].1, "model.json");
    }

    #[test]
    fn resources_set_animation() {
        let anim = SetAnimationSentence {
            animation: "idle".to_string(),
            ..Default::default()
        };
        let resources = anim.resources();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].0, ResourceKind::Animation);
        assert_eq!(resources[0].1, "idle.json");

        let anim2 = SetAnimationSentence {
            animation: "walk".to_string(),
            ..Default::default()
        };
        let resources2 = anim2.resources();
        assert_eq!(resources2.len(), 1);
        assert_eq!(resources2[0].1, "walk.json");
    }

    #[test]
    fn resources_call_scene() {
        let call = CallSceneSentence {
            scene: "1.txt".to_string(),
            ..Default::default()
        };
        let resources = call.resources();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].0, ResourceKind::Scene);
        assert_eq!(resources[0].1, "1.txt");
    }
}
