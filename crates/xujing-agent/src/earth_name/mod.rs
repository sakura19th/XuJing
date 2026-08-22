//! 地球人物姓名本地生成（对齐常见语种随机姓名能力；外语名音译为中文）。

use async_trait::async_trait;
use rand::seq::SliceRandom;
use rand::Rng;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::tool::{Tool, ToolError, ToolKind, ToolResult};

mod data_pools;
mod data_whole;
mod tool;

use data_pools::*;
use data_whole::*;
pub use tool::GenerateEarthNameTool;

pub const EARTH_NAME_TOOL: &str = "generate_earth_names";
/// 旧版中文 tool id（部分 API 拒收）；执行时映射到 [`EARTH_NAME_TOOL`]。
pub const EARTH_NAME_TOOL_LEGACY: &str = "生成地球人物姓名";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EarthName {
    pub zh: String,
    pub native: String,
    pub locale: String,
    pub gender: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenderFilter {
    Any,
    Male,
    Female,
}

impl GenderFilter {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "male" | "m" | "男" | "男性" => Self::Male,
            "female" | "f" | "女" | "女性" => Self::Female,
            _ => Self::Any,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Male => "male",
            Self::Female => "female",
        }
    }

    fn resolve(self, rng: &mut impl Rng) -> GenderFilter {
        match self {
            Self::Any => {
                if rng.gen_bool(0.5) {
                    Self::Male
                } else {
                    Self::Female
                }
            }
            other => other,
        }
    }
}

fn normalize_locale(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "zh" | "zh_cn" | "cn" | "chinese" | "汉语" | "中文" => "zh_CN",
        "en" | "en_us" | "us" | "english" | "英语" => "en_US",
        "ja" | "ja_jp" | "jp" | "japanese" | "日语" | "日本" => "ja_JP",
        "ko" | "ko_kr" | "kr" | "korean" | "韩语" | "韩国" => "ko_KR",
        "fr" | "fr_fr" | "french" | "法语" => "fr_FR",
        "de" | "de_de" | "german" | "德语" => "de_DE",
        "ru" | "ru_ru" | "russian" | "俄语" => "ru_RU",
        "es" | "es_es" | "spanish" | "西班牙语" => "es_ES",
        _ => "en_US",
    }
}

/// 生成 `count` 个唯一姓名（相对 `exclude` + 本批已出）。
pub fn generate_earth_names(
    locale: &str,
    gender: GenderFilter,
    count: usize,
    exclude: &[String],
) -> Vec<EarthName> {
    let locale = normalize_locale(locale);
    let count = count.clamp(1, 20);
    let mut exclude_set: HashSet<String> = exclude
        .iter()
        .flat_map(|s| {
            let t = s.trim();
            [
                t.to_string(),
                t.to_ascii_lowercase(),
                t.replace(['·', '•', ' ', '-'], ""),
            ]
        })
        .filter(|s| !s.is_empty())
        .collect();

    let mut rng = rand::thread_rng();
    let mut out = Vec::with_capacity(count);
    let mut attempts = 0usize;
    let max_attempts = count * 80 + 40;

    while out.len() < count && attempts < max_attempts {
        attempts += 1;
        let g = gender.resolve(&mut rng);
        let Some(name) = generate_one(locale, g, &mut rng) else {
            continue;
        };
        let keys = [
            name.zh.clone(),
            name.native.clone(),
            name.zh.replace('·', ""),
            name.native.to_ascii_lowercase(),
        ];
        if keys.iter().any(|k| exclude_set.contains(k)) {
            continue;
        }
        for k in keys {
            if !k.is_empty() {
                exclude_set.insert(k);
            }
        }
        out.push(name);
    }
    out
}

fn generate_one(locale: &str, gender: GenderFilter, rng: &mut impl Rng) -> Option<EarthName> {
    match locale {
        "zh_CN" => Some(gen_zh(gender, rng)),
        "en_US" => Some(gen_latin(
            EN_SURNAMES,
            en_given(gender),
            "en_US",
            gender,
            rng,
        )),
        "fr_FR" => Some(gen_latin(
            FR_SURNAMES,
            fr_given(gender),
            "fr_FR",
            gender,
            rng,
        )),
        "de_DE" => Some(gen_latin(
            DE_SURNAMES,
            de_given(gender),
            "de_DE",
            gender,
            rng,
        )),
        "es_ES" => Some(gen_latin(
            ES_SURNAMES,
            es_given(gender),
            "es_ES",
            gender,
            rng,
        )),
        "ru_RU" => Some(gen_ru(gender, rng)),
        "ja_JP" => Some(gen_ja(gender, rng)),
        "ko_KR" => Some(gen_ko(gender, rng)),
        _ => Some(gen_latin(
            EN_SURNAMES,
            en_given(gender),
            "en_US",
            gender,
            rng,
        )),
    }
}

fn pick<'a>(list: &[&'a str], rng: &mut impl Rng) -> &'a str {
    list.choose(rng).copied().unwrap_or(list[0])
}

fn gen_zh(gender: GenderFilter, rng: &mut impl Rng) -> EarthName {
    let surname = pick(ZH_SURNAMES, rng);
    let given = match gender {
        GenderFilter::Male => {
            format!("{}{}", pick(ZH_MALE_1, rng), pick(ZH_MALE_2, rng))
        }
        GenderFilter::Female => {
            format!("{}{}", pick(ZH_FEMALE_1, rng), pick(ZH_FEMALE_2, rng))
        }
        GenderFilter::Any => unreachable!(),
    };
    let full = format!("{surname}{given}");
    EarthName {
        zh: full.clone(),
        native: full,
        locale: "zh_CN".into(),
        gender: gender.as_str().into(),
    }
}

fn gen_latin(
    surnames: &[&str],
    givens: &[&str],
    locale: &str,
    gender: GenderFilter,
    rng: &mut impl Rng,
) -> EarthName {
    let given = pick(givens, rng);
    let surname = pick(surnames, rng);
    let native = format!("{given} {surname}");
    let zh = format!(
        "{}·{}",
        transliterate_word(given),
        transliterate_word(surname)
    );
    EarthName {
        zh,
        native,
        locale: locale.into(),
        gender: gender.as_str().into(),
    }
}

fn gen_ru(gender: GenderFilter, rng: &mut impl Rng) -> EarthName {
    let given = pick(ru_given(gender), rng);
    let surname = pick(RU_SURNAMES, rng);
    let native = format!("{given} {surname}");
    let zh = format!(
        "{}·{}",
        transliterate_word(given),
        transliterate_word(surname)
    );
    EarthName {
        zh,
        native,
        locale: "ru_RU".into(),
        gender: gender.as_str().into(),
    }
}

fn gen_ja(gender: GenderFilter, rng: &mut impl Rng) -> EarthName {
    let surname = pick(JA_SURNAMES, rng);
    let given = pick(ja_given(gender), rng);
    // 日文姓名多用汉字，可直接作中文主名；原文保留空格形式便于 aliases
    let zh = format!("{surname}{given}");
    let native = format!("{surname} {given}");
    EarthName {
        zh,
        native,
        locale: "ja_JP".into(),
        gender: gender.as_str().into(),
    }
}

fn gen_ko(gender: GenderFilter, rng: &mut impl Rng) -> EarthName {
    let surname = pick(KO_SURNAMES, rng);
    let given = pick(ko_given(gender), rng);
    let zh = format!("{surname}{given}");
    let native = format!("{surname} {given}");
    EarthName {
        zh,
        native,
        locale: "ko_KR".into(),
        gender: gender.as_str().into(),
    }
}

fn en_given(g: GenderFilter) -> &'static [&'static str] {
    match g {
        GenderFilter::Male => EN_MALE,
        GenderFilter::Female => EN_FEMALE,
        GenderFilter::Any => EN_MALE,
    }
}
fn fr_given(g: GenderFilter) -> &'static [&'static str] {
    match g {
        GenderFilter::Male => FR_MALE,
        GenderFilter::Female => FR_FEMALE,
        GenderFilter::Any => FR_MALE,
    }
}
fn de_given(g: GenderFilter) -> &'static [&'static str] {
    match g {
        GenderFilter::Male => DE_MALE,
        GenderFilter::Female => DE_FEMALE,
        GenderFilter::Any => DE_MALE,
    }
}
fn es_given(g: GenderFilter) -> &'static [&'static str] {
    match g {
        GenderFilter::Male => ES_MALE,
        GenderFilter::Female => ES_FEMALE,
        GenderFilter::Any => ES_MALE,
    }
}
fn ru_given(g: GenderFilter) -> &'static [&'static str] {
    match g {
        GenderFilter::Male => RU_MALE,
        GenderFilter::Female => RU_FEMALE,
        GenderFilter::Any => RU_MALE,
    }
}
fn ja_given(g: GenderFilter) -> &'static [&'static str] {
    match g {
        GenderFilter::Male => JA_MALE,
        GenderFilter::Female => JA_FEMALE,
        GenderFilter::Any => JA_MALE,
    }
}
fn ko_given(g: GenderFilter) -> &'static [&'static str] {
    match g {
        GenderFilter::Male => KO_MALE,
        GenderFilter::Female => KO_FEMALE,
        GenderFilter::Any => KO_MALE,
    }
}

/// 拉丁音节 → 常用汉字音译（确定性；覆盖常见人名片段）。
fn transliterate_word(word: &str) -> String {
    let lower = word.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return String::new();
    }
    if let Some(zh) = whole_map().get(lower.as_str()) {
        return (*zh).to_string();
    }
    let mut rest = lower.as_str();
    let mut out = String::new();
    while !rest.is_empty() {
        let mut matched = false;
        for (latin, han) in SYLLABLE_ZH {
            if rest.starts_with(latin) {
                out.push_str(han);
                rest = &rest[latin.len()..];
                matched = true;
                break;
            }
        }
        if !matched {
            let ch = rest.chars().next().unwrap();
            rest = &rest[ch.len_utf8()..];
            if ch.is_ascii_alphabetic() {
                out.push_str(fallback_letter(ch));
            }
        }
    }
    if out.is_empty() {
        lower
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .map(fallback_letter)
            .collect()
    } else {
        out
    }
}

fn fallback_letter(c: char) -> &'static str {
    match c.to_ascii_lowercase() {
        'a' => "阿",
        'b' => "布",
        'c' => "克",
        'd' => "德",
        'e' => "埃",
        'f' => "弗",
        'g' => "格",
        'h' => "赫",
        'i' => "伊",
        'j' => "杰",
        'k' => "卡",
        'l' => "尔",
        'm' => "姆",
        'n' => "恩",
        'o' => "奥",
        'p' => "普",
        'q' => "库",
        'r' => "尔",
        's' => "斯",
        't' => "特",
        'u' => "乌",
        'v' => "夫",
        'w' => "威",
        'x' => "克斯",
        'y' => "伊",
        'z' => "兹",
        _ => "·",
    }
}
