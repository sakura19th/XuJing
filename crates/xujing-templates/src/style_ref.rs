//! 项目根 `style_reference.txt` 硬加载 + 默认中国网文文风。
//!
//! 优先级（文风侧）：style_reference.txt > 库内文风技法 > 内置中国网文默认。
//! 抗 AI（body_deai）仍高于文风。

use std::path::{Path, PathBuf};

/// 项目根固定文件名。
pub const STYLE_REFERENCE_FILENAME: &str = "style_reference.txt";

/// 参考文风体积上限（字符数，约 80k 汉字量级）。
pub const STYLE_REFERENCE_MAX_CHARS: usize = 80_000;

/// 加载结果。
#[derive(Debug, Clone)]
pub struct StyleReferenceLoad {
    /// 文件存在且解码后非空。
    pub present: bool,
    /// 正文（可能已截断）。
    pub text: String,
    /// 是否因超限截断。
    pub truncated: bool,
    /// 缺失/空/读失败时的人读说明（可空）。
    pub note: String,
}

/// 解码：去 BOM 后 UTF-8，失败回退 GBK（与 extract 读小说一致）。
pub(crate) fn decode_text_bytes(bytes: &[u8]) -> Result<String, String> {
    let bytes = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &bytes[3..]
    } else {
        bytes
    };
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok(s.to_string());
    }
    let (cow, _enc, had_errors) = encoding_rs::GBK.decode(bytes);
    if had_errors && cow.chars().all(|c| c == '\u{FFFD}' || c.is_control()) {
        return Err("无法解码为 UTF-8/GBK".into());
    }
    Ok(cow.into_owned())
}

fn resolve_default_style_path(project_root: Option<&Path>) -> PathBuf {
    if let Some(root) = project_root {
        let in_project = root.join("config").join("default_cn_web_novel_style.txt");
        if in_project.is_file() {
            return in_project;
        }
    }
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("config")
        .join("default_cn_web_novel_style.txt");
    if from_manifest.is_file() {
        return from_manifest;
    }
    std::env::current_dir()
        .ok()
        .map(|c| c.join("config").join("default_cn_web_novel_style.txt"))
        .or_else(|| {
            xujing_assets::config_dir().map(|c| c.join("default_cn_web_novel_style.txt"))
        })
        .unwrap_or_else(|| PathBuf::from("config/default_cn_web_novel_style.txt"))
}

/// 题材文风种子目录名（相对 `config/`）。
pub const STYLE_SEEDS_DIR: &str = "style_seeds";

/// 从 premise 文本探测题材 key（确定性关键词表，专名无关；未命中返回 None）。
/// 顺序：先更具体的题材词，后宽泛词，避免「系统/现代」等宽词抢跑。
pub fn genre_from_text(text: &str) -> Option<&'static str> {
    // 顺序：先更具体的题材词，后宽泛词。喜剧须在「都市」之前，避免搞笑轻小说被冷峻都市种子抢走。
    const GENRE_KEYWORDS: &[(&str, &str)] = &[
        ("无限流", "wuxianliu"),
        ("快穿", "wuxianliu"),
        ("末世", "moshi"),
        ("废土", "moshi"),
        ("丧尸", "moshi"),
        ("武侠", "wuxia"),
        ("仙侠", "xuanhuan"),
        ("修真", "xuanhuan"),
        ("玄幻", "xuanhuan"),
        ("西幻", "xuanhuan"),
        ("赛博", "kehuan"),
        ("星际", "kehuan"),
        ("科幻", "kehuan"),
        ("刑侦", "xuanyi"),
        ("惊悚", "xuanyi"),
        ("推理", "xuanyi"),
        ("灵异", "xuanyi"),
        ("悬疑", "xuanyi"),
        ("甜宠", "tianchong"),
        ("言情", "tianchong"),
        ("恋爱", "tianchong"),
        ("古言", "lishi"),
        ("权谋", "lishi"),
        ("历史", "lishi"),
        ("日常搞笑", "xiju"),
        ("轻小说", "xiju"),
        ("搞笑", "xiju"),
        ("喜剧", "xiju"),
        ("职场", "dushi"),
        ("都市", "dushi"),
    ];
    GENRE_KEYWORDS
        .iter()
        .find(|(kw, _)| text.contains(kw))
        .map(|(_, file)| *file)
}

/// 是否为喜剧 / 轻小说搞笑基调（供大纲/Goal/技法选型分叉）。
pub fn is_comedy_tone(text: &str) -> bool {
    genre_from_text(text) == Some("xiju")
        || text.contains("喜剧")
        || text.contains("搞笑")
        || text.contains("轻小说")
}

/// 解析某题材种子文件路径（优先项目内 config/style_seeds/，再仓库，再当前目录）。
fn resolve_seed_path(project_root: Option<&Path>, genre_key: &str) -> Option<PathBuf> {
    let fname = format!("{genre_key}.txt");
    if let Some(root) = project_root {
        let in_project = root.join("config").join(STYLE_SEEDS_DIR).join(&fname);
        if in_project.is_file() {
            return Some(in_project);
        }
    }
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("config")
        .join(STYLE_SEEDS_DIR)
        .join(&fname);
    if from_manifest.is_file() {
        return Some(from_manifest);
    }
    std::env::current_dir()
        .ok()
        .map(|c| c.join("config").join(STYLE_SEEDS_DIR).join(&fname))
        .filter(|p| p.is_file())
        .or_else(|| {
            xujing_assets::config_dir()
                .map(|c| c.join(STYLE_SEEDS_DIR).join(&fname))
                .filter(|p| p.is_file())
        })
}

/// 加载某题材文风种子正文；无文件/空返回 None。
pub fn style_seed_for_genre(project_root: Option<&Path>, genre_key: &str) -> Option<String> {
    let path = resolve_seed_path(project_root, genre_key)?;
    let bytes = std::fs::read(&path).ok()?;
    let s = decode_text_bytes(&bytes).ok()?;
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// 给定 premise 文本，探测题材并返回对应种子正文；未命中返回 None。
pub fn style_seed_from_premise(project_root: Option<&Path>, premise_text: &str) -> Option<String> {
    let key = genre_from_text(premise_text)?;
    style_seed_for_genre(project_root, key)
}

/// 内置「中国网文文风」默认（可被项目/仓库 config 覆盖）。
pub fn default_cn_web_novel_style(project_root: Option<&Path>) -> String {
    let path = resolve_default_style_path(project_root);
    if let Ok(bytes) = std::fs::read(&path) {
        if let Ok(s) = decode_text_bytes(&bytes) {
            let t = s.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    FALLBACK_CN_WEB_NOVEL_STYLE.to_string()
}

/// 将文风锚文本写入项目根 `style_reference.txt`（/style-sample save 固化样段用）。
/// 已有文件先备份为 `style_reference.txt.bak`（只保留最近一份）；返回写入路径。
pub fn save_style_reference(project_root: Option<&Path>, text: &str) -> std::io::Result<PathBuf> {
    let Some(root) = project_root else {
        return Err(std::io::Error::other("未提供项目根，无法写入 style_reference.txt"));
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(std::io::Error::other("文风锚文本为空，拒绝写入"));
    }
    let path = root.join(STYLE_REFERENCE_FILENAME);
    if path.is_file() {
        let bak = root.join(format!("{STYLE_REFERENCE_FILENAME}.bak"));
        std::fs::copy(&path, &bak)?;
    }
    std::fs::write(&path, format!("{trimmed}\n"))?;
    Ok(path)
}

const FALLBACK_CN_WEB_NOVEL_STYLE: &str = "\
【默认·中国网文文风】\n\
节奏：冲突推进为主，章有起承与章末钩子；信息跟着场面走，少空转。\n\
画面：白描可感细节，让读者跟着人在场，不堆辞藻清单。\n\
对话：口语完整、有温度、一张嘴能听出是谁。\n\
情绪：落到身体反应与物件，少直喊主题、少旁白代读观感。\n\
视角：贴当前视角可知范围；设定戏内讲清。\n\
氛围：网文爽感与人情温度并存；读起来顺、跟得上。\n\
表露：中国小学生也能看得懂；设定可深，句子须浅。";

/// 从项目根加载 `style_reference.txt`。
pub fn load_style_reference(project_root: Option<&Path>) -> StyleReferenceLoad {
    let Some(root) = project_root else {
        return StyleReferenceLoad {
            present: false,
            text: String::new(),
            truncated: false,
            note: "未提供项目根，无法加载 style_reference.txt".into(),
        };
    };
    let path = root.join(STYLE_REFERENCE_FILENAME);
    if !path.is_file() {
        return StyleReferenceLoad {
            present: false,
            text: String::new(),
            truncated: false,
            note: format!(
                "未放置 {STYLE_REFERENCE_FILENAME}（可在项目根创建并粘贴范文/感觉描述）"
            ),
        };
    }
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            return StyleReferenceLoad {
                present: false,
                text: String::new(),
                truncated: false,
                note: format!("读取 {STYLE_REFERENCE_FILENAME} 失败：{e}"),
            };
        }
    };
    let raw = match decode_text_bytes(&bytes) {
        Ok(s) => s,
        Err(e) => {
            return StyleReferenceLoad {
                present: false,
                text: String::new(),
                truncated: false,
                note: format!("解码 {STYLE_REFERENCE_FILENAME} 失败：{e}"),
            };
        }
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return StyleReferenceLoad {
            present: false,
            text: String::new(),
            truncated: false,
            note: format!("{STYLE_REFERENCE_FILENAME} 为空，未作参考"),
        };
    }
    let (text, truncated) = if trimmed.chars().count() > STYLE_REFERENCE_MAX_CHARS {
        let cut: String = trimmed.chars().take(STYLE_REFERENCE_MAX_CHARS).collect();
        (format!("{cut}\n…（已截断，上限 {STYLE_REFERENCE_MAX_CHARS} 字）"), true)
    } else {
        (trimmed.to_string(), false)
    };
    StyleReferenceLoad {
        present: true,
        text,
        truncated,
        note: String::new(),
    }
}

/// 拼装注入块：参考 txt（硬）+ 题材种子 + 技法辅说明 + 无技法时默认中国网文。
///
/// `has_craft_style`：库内是否有可用文风技法（prompt/profile 非空）。
/// `deai_highest`：抗AI是否仍为最高优先（仅 polish 保留兜底时为 true；
/// body/drive/audit 生成与审计侧为 false，文风优先级为 参考 > 题材种子 > 全局技法 > 库内技法 > 默认）。
/// `style_seed`：已加载的题材文风种子正文（按 genre 命中；无则 None）。
pub fn render_style_guidance_block(
    project_root: Option<&Path>,
    has_craft_style: bool,
    deai_highest: bool,
    style_seed: Option<&str>,
) -> String {
    let loaded = load_style_reference(project_root);
    let default_style = default_cn_web_novel_style(project_root);

    let mut parts = Vec::new();
    let priority_text = if deai_highest {
        "【文风优先级】抗AI（body_deai）> 本参考（style_reference.txt）> 题材文风种子 > 库内文风技法 > 默认中国网文。\n\
与参考冲突时听参考；与抗AI冲突时听抗AI。文风以节奏感、画面感、对话温度、情绪氛围、视角贴身为主，少用字数/处数配额。"
    } else {
        "【文风优先级】本参考（style_reference.txt）> 题材文风种子 > 全局技法五类 > 库内文风技法 > 默认中国网文。\n\
与技法冲突时听参考。文风以节奏感、画面感、对话温度、情绪氛围、视角贴身为主，少用字数/处数配额。"
    };
    parts.push(priority_text.to_string());

    if loaded.present {
        let trunc_note = if loaded.truncated {
            "\n（注：参考正文已截断）"
        } else {
            ""
        };
        parts.push(format!(
            "【style_reference.txt · 硬参考·最高优先】{trunc_note}\n{}",
            loaded.text
        ));
    } else {
        parts.push(format!(
            "【style_reference.txt】{}\n（当前无用户参考文，按下方题材种子/默认/技法执行）",
            if loaded.note.is_empty() {
                "未放置"
            } else {
                loaded.note.as_str()
            }
        ));
    }

    if let Some(seed) = style_seed {
        parts.push(format!(
            "【题材文风种子 · 按题材命中，次于 style_reference、高于技法/默认】\n{seed}"
        ));
    }

    if has_craft_style {
        parts.push(
            "【库内文风技法】已注入（见「叙事技法参考」中 writing_styles / style_profile）。\
**仅为辅**：与 style_reference 冲突时听参考；无参考时技法可指导句式与节奏。"
                .into(),
        );
    } else {
        parts.push(format!(
            "【无库内文风技法 → 默认中国网文】\n{default_style}"
        ));
    }

    // 有参考但无技法时，默认仍作兜底补充（参考优先，默认补缺口）
    if loaded.present && has_craft_style {
        // 仅提示默认存在，不整段重复
        parts.push(
            "【默认中国网文】已有参考与技法时不强制套用；若参考未覆盖的氛围空白，可轻度参照默认网文节奏与口语温度。"
                .into(),
        );
    } else if loaded.present && !has_craft_style {
        // 已在上面贴了默认全文
    }

    parts.join("\n\n")
}

/// Drive 拍 gen/改稿用户指令近端摘录上限（字符；避免把全文再灌进 user）。
pub const STYLE_REFERENCE_EXCERPT_CHARS: usize = 2000;

/// 从 `style_reference.txt` 截一段可读摘录，供拍级用户指令近端模仿。
/// 无文件或空文返回空串（调用方不注入块）。
pub fn style_reference_excerpt(project_root: Option<&Path>, max_chars: usize) -> String {
    let loaded = load_style_reference(project_root);
    if !loaded.present {
        return String::new();
    }
    let t = loaded.text.trim();
    if t.is_empty() {
        return String::new();
    }
    let max = max_chars.max(200);
    let n = t.chars().count();
    if n <= max {
        return t.to_string();
    }
    let take: String = t.chars().take(max).collect();
    format!("{take}\n…（文风摘录已截断；完整参考见 system）")
}

/// 仅供 extract 模板：短说明 + 参考正文（无则注明 + 默认摘要）。
pub fn style_reference_for_extract(project_root: Option<&Path>) -> String {
    let loaded = load_style_reference(project_root);
    if loaded.present {
        let trunc = if loaded.truncated { "（已截断）" } else { "" };
        format!(
            "【用户文风硬参考 style_reference.txt】{trunc}\n\
提取/汇总/审计时须学习其节奏感、画面感、对话温度、情绪氛围、视角贴身；与档案冲突时以参考为准。\n---\n{}\n---",
            loaded.text
        )
    } else {
        let def = default_cn_web_novel_style(project_root);
        format!(
            "【无 style_reference.txt】{}\n提取时以样本写法为主；若样本风格模糊，可对齐默认中国网文氛围：\n{def}",
            if loaded.note.is_empty() {
                "未放置"
            } else {
                loaded.note.as_str()
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn missing_file_not_present() {
        let dir = tempdir().unwrap();
        let load = load_style_reference(Some(dir.path()));
        assert!(!load.present);
        assert!(load.note.contains("style_reference") || load.note.contains("未放置"));
    }

    #[test]
    fn loads_utf8_content() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join(STYLE_REFERENCE_FILENAME),
            "冷峻短句，雨夜金属味。",
        )
        .unwrap();
        let load = load_style_reference(Some(dir.path()));
        assert!(load.present);
        assert!(load.text.contains("冷峻短句"));
        assert!(!load.truncated);
    }

    #[test]
    fn truncates_long_content() {
        let dir = tempdir().unwrap();
        let long: String = "字".repeat(STYLE_REFERENCE_MAX_CHARS + 100);
        fs::write(dir.path().join(STYLE_REFERENCE_FILENAME), &long).unwrap();
        let load = load_style_reference(Some(dir.path()));
        assert!(load.present);
        assert!(load.truncated);
        assert!(load.text.contains("已截断"));
    }

    #[test]
    fn guidance_without_craft_includes_default() {
        let dir = tempdir().unwrap();
        let block = render_style_guidance_block(Some(dir.path()), false, false, None);
        assert!(block.contains("中国网文") || block.contains("默认"));
        assert!(block.contains("优先级") || block.contains("抗AI"));
    }

    #[test]
    fn guidance_with_reference_includes_text() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join(STYLE_REFERENCE_FILENAME),
            "参考：极简白描。",
        )
        .unwrap();
        let block = render_style_guidance_block(Some(dir.path()), true, true, None);
        assert!(block.contains("极简白描"));
        assert!(block.contains("硬参考") || block.contains("style_reference"));
    }

    #[test]
    fn default_style_nonempty() {
        let s = default_cn_web_novel_style(None);
        assert!(!s.trim().is_empty());
        assert!(s.contains("网文") || s.contains("节奏"));
    }

    #[test]
    fn excerpt_empty_without_file() {
        let dir = tempdir().unwrap();
        assert!(style_reference_excerpt(Some(dir.path()), 500).is_empty());
    }

    #[test]
    fn excerpt_truncates_and_keeps_content() {
        let dir = tempdir().unwrap();
        let body: String = "甲".repeat(3000);
        fs::write(dir.path().join(STYLE_REFERENCE_FILENAME), &body).unwrap();
        let ex = style_reference_excerpt(Some(dir.path()), 500);
        assert!(!ex.is_empty());
        assert!(ex.contains("甲"));
        assert!(ex.contains("截断") || ex.chars().count() <= 600);
    }

    #[test]
    fn genre_comedy_beats_dushi() {
        assert_eq!(
            genre_from_text("都市异能搞笑轻小说"),
            Some("xiju"),
            "搞笑轻小说不得被「都市」抢成冷峻 dushi"
        );
        assert_eq!(genre_from_text("喜剧日常开盲盒"), Some("xiju"));
        assert_eq!(genre_from_text("都市职场"), Some("dushi"));
        assert!(is_comedy_tone("都市异能 + 搞笑日常"));
        assert!(!is_comedy_tone("都市异能正剧"));
    }

    #[test]
    fn save_style_reference_writes_and_backs_up() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join(STYLE_REFERENCE_FILENAME), "旧参考").unwrap();
        let path = save_style_reference(Some(root), "  新样段  ").unwrap();
        assert_eq!(path, root.join(STYLE_REFERENCE_FILENAME));
        let loaded = load_style_reference(Some(root));
        assert!(loaded.present);
        assert_eq!(loaded.text, "新样段");
        // 旧文件备份保留
        let bak = fs::read_to_string(root.join(format!("{STYLE_REFERENCE_FILENAME}.bak"))).unwrap();
        assert_eq!(bak, "旧参考");
        // 空文本拒绝
        assert!(save_style_reference(Some(root), "   ").is_err());
        // 无项目根拒绝
        assert!(save_style_reference(None, "x").is_err());
    }
}
