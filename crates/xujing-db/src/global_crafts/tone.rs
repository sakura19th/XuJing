//! 全局技法目录与本书基调的匹配度（comedy 等），避免最近提取的压抑卡霸占目录头。

/// 技法相对本书基调的匹配档。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CraftToneFit {
    /// 与基调合拍，可作主卡。
    Match = 0,
    /// 中性/弱相关，可作辅卡。
    Weak = 1,
    /// 明显跑调，禁止当主卡；目录沉底。
    Mismatch = 2,
}

impl CraftToneFit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Match => "match",
            Self::Weak => "weak",
            Self::Mismatch => "mismatch",
        }
    }

    pub fn from_str_loose(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "match" => Some(Self::Match),
            "weak" => Some(Self::Weak),
            "mismatch" => Some(Self::Mismatch),
            _ => None,
        }
    }
}

/// 规范化基调标签：comedy / drama / default。
pub fn normalize_craft_tone(raw: Option<&str>) -> Option<&'static str> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return None;
    };
    let lower = s.to_ascii_lowercase();
    if lower == "comedy"
        || lower == "xiju"
        || s.contains("喜剧")
        || s.contains("搞笑")
        || s.contains("轻小说")
    {
        return Some("comedy");
    }
    if lower == "drama"
        || s.contains("正剧")
        || s.contains("压抑")
        || s.contains("惊悚")
    {
        return Some("drama");
    }
    if lower == "default" || lower == "neutral" {
        return Some("default");
    }
    None
}

/// 从 premise / 目标文本推断技法选型基调。
pub fn craft_tone_from_text(text: &str) -> Option<&'static str> {
    if text.contains("日常搞笑")
        || text.contains("轻小说")
        || text.contains("搞笑")
        || text.contains("喜剧")
        || text.contains("开盲盒")
    {
        return Some("comedy");
    }
    if text.contains("正剧压抑") || text.contains("生存惊悚") {
        return Some("drama");
    }
    None
}

const COMEDY_MISMATCH: &[&str] = &[
    "压抑",
    "异化",
    "恐怖",
    "绝望",
    "威压",
    "绝境",
    "求生",
    "厉鬼",
    "鬼屋",
    "规则怪谈",
    "死亡副本",
    "复仇清算",
    "宿敌崩灭",
    "高威胁",
];

const COMEDY_MATCH: &[&str] = &[
    "喜剧",
    "搞笑",
    "吐槽",
    "误会",
    "日常",
    "反差",
    "预期落差",
    "认知反转",
    "荒诞",
    "开盲盒",
    "圆谎",
    "comic",
];

/// 按本书基调给单张卡打分（看 name + when_to_use）。
pub fn score_craft_tone_fit(tone: Option<&str>, name: &str, when_to_use: &str) -> CraftToneFit {
    let Some(tone) = normalize_craft_tone(tone) else {
        return CraftToneFit::Weak;
    };
    let hay = format!("{name} {when_to_use}");
    match tone {
        "comedy" => {
            if COMEDY_MISMATCH.iter().any(|k| hay.contains(k)) {
                CraftToneFit::Mismatch
            } else if COMEDY_MATCH.iter().any(|k| hay.contains(k)) {
                CraftToneFit::Match
            } else {
                CraftToneFit::Weak
            }
        }
        "drama" => {
            // 正剧：压抑/绝境类可为 match；纯搞笑担当沉为 weak（不强制 mismatch）
            if COMEDY_MISMATCH.iter().any(|k| hay.contains(k)) {
                CraftToneFit::Match
            } else if hay.contains("搞笑担当") || hay.contains("喜剧") {
                CraftToneFit::Weak
            } else {
                CraftToneFit::Weak
            }
        }
        _ => CraftToneFit::Weak,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comedy_sinks_oppression_cards() {
        assert_eq!(
            score_craft_tone_fit(Some("comedy"), "绝境求生与限时行动", "高压限时"),
            CraftToneFit::Mismatch
        );
        assert_eq!(
            score_craft_tone_fit(Some("comedy"), "群体压抑/异化氛围渲染", ""),
            CraftToneFit::Mismatch
        );
        assert_eq!(
            score_craft_tone_fit(Some("comedy"), "沉默守护型厉鬼配角", "灵异"),
            CraftToneFit::Mismatch
        );
        assert_eq!(
            score_craft_tone_fit(Some("comedy"), "预期落差与认知反转", "笑点"),
            CraftToneFit::Match
        );
    }

    #[test]
    fn tone_from_premise_text() {
        assert_eq!(
            craft_tone_from_text("都市异能搞笑轻小说"),
            Some("comedy")
        );
        assert_eq!(craft_tone_from_text("都市异能正剧"), None);
    }
}
