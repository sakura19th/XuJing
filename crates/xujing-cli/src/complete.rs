//! 斜杠指令名与已知参数的 Tab 补全候选。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use xujing_commands::CommandRegistry;
use xujing_db::ProjectRepo;

use crate::config::LlmProfile;

#[derive(Debug, Clone)]
pub struct CompletionItem {
    pub label: String,
    pub detail: String,
    /// 替换 replace_range 的完整文本（常含尾随空格便于继续填参）。
    pub insert: String,
}

#[derive(Debug, Clone)]
pub struct SuggestResult {
    pub items: Vec<CompletionItem>,
    /// 字符索引 [start, end)
    pub replace_range: (usize, usize),
}

#[derive(Debug, Clone)]
pub struct CompletionPopup {
    pub items: Vec<CompletionItem>,
    pub selected: usize,
    pub replace_range: (usize, usize),
}

impl CompletionPopup {
    pub fn from_suggest(s: SuggestResult) -> Option<Self> {
        if s.items.is_empty() {
            return None;
        }
        Some(Self {
            items: s.items,
            selected: 0,
            replace_range: s.replace_range,
        })
    }

    pub fn selected_item(&self) -> Option<&CompletionItem> {
        self.items.get(self.selected)
    }

    pub fn select_next(&mut self) {
        if !self.items.is_empty() {
            self.selected = (self.selected + 1) % self.items.len();
        }
    }

    pub fn select_prev(&mut self) {
        if !self.items.is_empty() {
            self.selected = if self.selected == 0 {
                self.items.len() - 1
            } else {
                self.selected - 1
            };
        }
    }

    /// 相对当前 token 文本的 ghost 后缀（虚字符）。
    pub fn ghost_suffix(&self, text: &str) -> String {
        let Some(item) = self.selected_item() else {
            return String::new();
        };
        let (start, end) = self.replace_range;
        let chars: Vec<char> = text.chars().collect();
        let end = end.min(chars.len());
        let start = start.min(end);
        let current: String = chars[start..end].iter().collect();
        let insert = &item.insert;
        // 大小写不敏感前缀匹配
        let cur_lower = current.to_ascii_lowercase();
        let ins_lower = insert.to_ascii_lowercase();
        if ins_lower.starts_with(&cur_lower) && insert.len() >= current.len() {
            // 按字符切后缀
            let cur_chars: Vec<char> = current.chars().collect();
            let ins_chars: Vec<char> = insert.chars().collect();
            if ins_chars.len() >= cur_chars.len()
                && ins_chars[..cur_chars.len()]
                    .iter()
                    .zip(cur_chars.iter())
                    .all(|(a, b)| a.eq_ignore_ascii_case(b))
            {
                return ins_chars[cur_chars.len()..].iter().collect();
            }
        }
        String::new()
    }
}

/// 按光标位置解析并生成候选。
pub fn suggest(
    text: &str,
    cursor: usize,
    commands: &CommandRegistry,
    profiles: &HashMap<String, LlmProfile>,
    conn: &Arc<Mutex<Connection>>,
    project_id: &str,
    // (id, title, turn_count) 已按最新优先排序
    resume_sessions: &[(String, String, u32)],
    project_root: &std::path::Path,
    extractor_dir: &str,
) -> Option<SuggestResult> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    if chars.is_empty() || chars[0] != '/' {
        return None;
    }

    let tokens = tokenize(&chars);
    if tokens.is_empty() {
        return None;
    }

    // 光标落在哪个 token？（光标在 token 末尾空白处时，补下一参数）
    let in_token = tokens
        .iter()
        .position(|t| cursor > t.start && cursor <= t.end)
        .or_else(|| {
            // 光标在空白：若在某 token 之后，视为下一参数空前缀
            if cursor <= tokens[0].start {
                Some(0)
            } else {
                None
            }
        });

    // 命令名：第一个 token（含 /）
    let cmd_tok = &tokens[0];
    let cmd_name: String = chars[cmd_tok.start + 1..cmd_tok.end].iter().collect();

    // 仍在命令名上
    if in_token == Some(0) || (tokens.len() == 1 && cursor <= cmd_tok.end) {
        let prefix: String = chars[cmd_tok.start + 1..cursor.min(cmd_tok.end)]
            .iter()
            .collect();
        let names = commands.completions(&prefix);
        let items: Vec<_> = names
            .into_iter()
            .map(|n| CompletionItem {
                label: format!("/{n}"),
                detail: "指令".into(),
                insert: format!("/{n} "),
            })
            .collect();
        return Some(SuggestResult {
            items,
            replace_range: (cmd_tok.start, cmd_tok.end),
        })
        .filter(|s| !s.items.is_empty());
    }

    // 参数补全：光标在第二+ token，或命令后空白处
    let (arg_start, arg_end, prefix) = if let Some(idx) = in_token.filter(|&i| i >= 1) {
        let t = &tokens[idx];
        let prefix: String = chars[t.start..cursor.min(t.end)].iter().collect();
        (t.start, t.end, prefix)
    } else {
        // 落在命令后空白 → 空参数前缀，替换范围为光标处的空区间
        (cursor, cursor, String::new())
    };

    let cmd = cmd_name.to_ascii_lowercase();
    // extract 多段参数
    if cmd == "extract" {
        return suggest_extract(&tokens, &chars, cursor, &prefix, arg_start, arg_end, project_root, extractor_dir);
    }
    if cmd == "gc" || cmd == "global-crafts" {
        return suggest_gc(&tokens, &chars, cursor, &prefix, arg_start, arg_end, project_root, extractor_dir);
    }
    let items = match cmd.as_str() {
        "model" => profile_items(profiles, &prefix),
        "scene" => scene_items(conn, project_id, &prefix),
        "character" => character_items(conn, project_id, &prefix),
        "agent" => filter_static(
            &[
                ("main", "主叙事线程"),
                ("worldbuild", "建设定线程"),
                ("outline", "大纲线程"),
                ("body", "正文写作线程"),
                ("maintain", "库维护线程"),
                ("character", "人物创建/修改线程"),
                ("shuangdian", "爽点设计线程"),
                ("editor", "编辑审定线程（只读）"),
                ("polish", "正文润色线程"),
                ("drive", "正文驱动闭环（细纲→正文→采纳）"),
                ("lore", "设定查询线程"),
            ],
            &prefix,
            false,
        ),
        "drive" => filter_static(
            &[
                ("1", "Drive 写第1章"),
                ("status", "查看 Drive 阶段"),
            ],
            &prefix,
            false,
        ),
        "outline" => filter_static(
            &[
                ("status", "查看大纲进度"),
                ("audit", "执行 outline_audit"),
            ],
            &prefix,
            false,
        ),
        "write" => filter_static(
            &[
                ("status", "查看写作进度"),
                ("audit", "执行 body_audit"),
                ("1", "写第1章"),
            ],
            &prefix,
            false,
        ),
        "worldbuild" => filter_static(
            &[
                ("status", "查看建设定进度"),
                ("audit", "执行 worldbuild_audit"),
            ],
            &prefix,
            false,
        ),
        "maintain" => filter_static(
            &[
                ("status", "查看库体检摘要"),
                ("audit", "执行 maintain_audit"),
            ],
            &prefix,
            false,
        ),
        "editor" => filter_static(
            &[
                ("audit", "执行 editor_audit"),
                ("status", "进入编辑审定线程"),
            ],
            &prefix,
            false,
        ),
        "goal" | "goal-auto" => filter_static(
            &[
                ("status", "查看当前 Goal"),
                ("pause", "暂停自动续跑"),
                ("resume", "恢复自动续跑"),
                ("clear", "清除 Goal"),
            ],
            &prefix,
            false,
        ),
        "history" => filter_static(
            &[
                ("5", "最近 5 条"),
                ("10", "最近 10 条"),
                ("20", "最近 20 条"),
                ("50", "最近 50 条"),
            ],
            &prefix,
            false,
        ),
        "mode" => mode_items(&tokens, &chars, cursor, &prefix),
        "resume" => resume_items(resume_sessions, &prefix),
        _ => Vec::new(),
    };

    if items.is_empty() {
        return None;
    }
    Some(SuggestResult {
        items,
        replace_range: (arg_start, arg_end),
    })
}

struct Tok {
    start: usize,
    end: usize,
}

fn tokenize(chars: &[char]) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        out.push(Tok { start, end: i });
    }
    out
}

fn filter_prefix(label: &str, prefix: &str) -> bool {
    label
        .to_ascii_lowercase()
        .starts_with(&prefix.to_ascii_lowercase())
}

fn filter_static(pairs: &[(&str, &str)], prefix: &str, trailing_space: bool) -> Vec<CompletionItem> {
    pairs
        .iter()
        .filter(|(l, _)| filter_prefix(l, prefix))
        .map(|(l, d)| CompletionItem {
            label: (*l).into(),
            detail: (*d).into(),
            insert: if trailing_space {
                format!("{l} ")
            } else {
                (*l).into()
            },
        })
        .collect()
}

fn profile_items(profiles: &HashMap<String, LlmProfile>, prefix: &str) -> Vec<CompletionItem> {
    let mut names: Vec<_> = profiles.keys().cloned().collect();
    names.sort();
    names
        .into_iter()
        .filter(|n| filter_prefix(n, prefix))
        .map(|n| {
            let p = &profiles[&n];
            CompletionItem {
                label: n.clone(),
                detail: format!("{}/{}", p.provider, p.model),
                insert: n,
            }
        })
        .collect()
}

fn scene_items(conn: &Arc<Mutex<Connection>>, project_id: &str, prefix: &str) -> Vec<CompletionItem> {
    let Ok(guard) = conn.lock() else {
        return Vec::new();
    };
    let Ok(scenes) = ProjectRepo::new(&guard).list_scenes(project_id) else {
        return Vec::new();
    };
    scenes
        .into_iter()
        .filter(|s| filter_prefix(&s.name, prefix))
        .map(|s| CompletionItem {
            label: s.name.clone(),
            detail: "场景".into(),
            insert: s.name,
        })
        .collect()
}

fn character_items(
    conn: &Arc<Mutex<Connection>>,
    project_id: &str,
    prefix: &str,
) -> Vec<CompletionItem> {
    let Ok(guard) = conn.lock() else {
        return Vec::new();
    };
    let Ok(chars) = ProjectRepo::new(&guard).list_characters(project_id) else {
        return Vec::new();
    };
    chars
        .into_iter()
        .filter(|c| filter_prefix(&c.name, prefix))
        .map(|c| CompletionItem {
            label: c.name.clone(),
            detail: "角色".into(),
            insert: c.name,
        })
        .collect()
}

fn mode_items(tokens: &[Tok], chars: &[char], cursor: usize, prefix: &str) -> Vec<CompletionItem> {
    // /mode [sandbox|approval] <value> 或 /mode <value>
    let second: Option<String> = tokens.get(1).map(|t| chars[t.start..t.end].iter().collect());
    let on_third = tokens.len() >= 2
        && tokens
            .get(2)
            .map(|t| cursor > t.start || cursor >= t.start)
            .unwrap_or(cursor > tokens[1].end);

    if let Some(ref s) = second {
        let s_l = s.to_ascii_lowercase();
        if s_l == "sandbox" && (tokens.len() == 2 && cursor > tokens[1].end || on_third) {
            return filter_static(
                &[
                    ("read-only", "只读"),
                    ("workspace-write", "工作区可写"),
                    ("danger-full-access", "危险全权"),
                ],
                prefix,
                false,
            );
        }
        if s_l == "approval" && (tokens.len() == 2 && cursor > tokens[1].end || on_third) {
            return filter_static(
                &[
                    ("untrusted", "均需确认"),
                    ("on-request", "按需确认"),
                    ("never", "从不询问"),
                ],
                prefix,
                false,
            );
        }
    }

    // 第一参数：关键字或直接沙箱/审批值
    filter_static(
        &[
            ("sandbox", "设置沙箱"),
            ("approval", "设置审批"),
            ("read-only", "沙箱：只读"),
            ("workspace-write", "沙箱：工作区可写"),
            ("danger-full-access", "沙箱：危险全权"),
            ("untrusted", "审批：均需确认"),
            ("on-request", "审批：按需"),
            ("never", "审批：从不"),
        ],
        prefix,
        true,
    )
}

fn suggest_extract(
    tokens: &[Tok],
    chars: &[char],
    cursor: usize,
    _prefix: &str,
    arg_start: usize,
    arg_end: usize,
    project_root: &std::path::Path,
    extractor_dir: &str,
) -> Option<SuggestResult> {
    let tok_str = |i: usize| -> String {
        tokens
            .get(i)
            .map(|t| chars[t.start..t.end].iter().collect())
            .unwrap_or_default()
    };
    let tok_prefix = |i: usize| -> String {
        tokens
            .get(i)
            .map(|t| chars[t.start..cursor.min(t.end)].iter().collect())
            .unwrap_or_default()
    };

    // 参数序号：0=/extract 1=verb 2=file|stage|run 3=run(for back)
    let arg_i = if tokens.len() <= 1 {
        1
    } else if cursor > tokens[tokens.len() - 1].end {
        tokens.len() // 下一空参数
    } else {
        tokens
            .iter()
            .position(|t| cursor > t.start && cursor <= t.end)
            .unwrap_or(1)
            .max(1)
    };

    let (items, rs, re) = if arg_i == 1 {
        let p = if tokens.len() >= 2 {
            tok_prefix(1)
        } else {
            String::new()
        };
        let items = filter_static(
            &[
                ("run", "对新小说跑技法提取"),
                ("reverse", "逆向写世界实例"),
                ("resume", "断点续跑"),
                ("back", "退回阶段重跑"),
                ("runs", "列出提取记录"),
            ],
            &p,
            true,
        );
        let (rs, re) = if tokens.len() >= 2 {
            (tokens[1].start, tokens[1].end.max(cursor))
        } else {
            (arg_start, arg_end)
        };
        (items, rs, re)
    } else {
        let verb = tok_str(1).to_ascii_lowercase();
        match verb.as_str() {
            "run" => {
                // /extract run [kind] [file] [--chunks=N]
                if arg_i == 2 {
                    let p = if tokens.len() >= 3 {
                        tok_prefix(2)
                    } else {
                        String::new()
                    };
                    let (rs, re) = if tokens.len() >= 3 {
                        (tokens[2].start, tokens[2].end.max(cursor))
                    } else {
                        (cursor, cursor)
                    };
                    if p.starts_with('-') {
                        let items = filter_static(
                            &[
                                ("--chunks=1", "只分析前1段"),
                                ("--chunks=3", "只分析前3段"),
                                ("--chunks=2-10", "第2–10段"),
                                ("--chapters=3", "只取前3章"),
                                ("--chapters=10", "只取前10章"),
                                ("--chapters=2-5", "第2–5章"),
                                ("--brief=", "自定义提取意图"),
                            ],
                            &p,
                            true,
                        );
                        (items, rs, re)
                    } else {
                        let kinds = filter_static(
                            &[
                                ("writing_style", "文风（默认）"),
                                ("outline_master", "总纲技法"),
                                ("master", "总纲别名"),
                                ("outline_volume_chapter", "卷章大纲技法"),
                                ("vc", "卷章别名"),
                                ("outline_beats", "细纲技法"),
                                ("beats", "细纲别名"),
                                ("character", "人物塑造技法"),
                                ("char", "人物别名"),
                                ("shuangdian", "爽点技法"),
                                ("sd", "爽点别名"),
                                ("custom", "自定义技法"),
                            ],
                            &p,
                            true,
                        );
                        let novels = extract_novel_items(project_root, extractor_dir, &p);
                        let mut items = kinds;
                        items.extend(novels);
                        (items, rs, re)
                    }
                } else {
                    // 第 3+ 参：文件名或 --chunks= / --chapters= / --brief=
                    let p = if arg_i < tokens.len() {
                        tok_prefix(arg_i)
                    } else {
                        String::new()
                    };
                    let (rs, re) = if arg_i < tokens.len() {
                        (tokens[arg_i].start, tokens[arg_i].end.max(cursor))
                    } else {
                        (cursor, cursor)
                    };
                    let mut items = Vec::new();
                    if !p.starts_with('-') {
                        items.extend(extract_novel_items(project_root, extractor_dir, &p));
                    }
                    items.extend(filter_static(
                        &[
                            ("--chunks=1", "只分析前1段"),
                            ("--chunks=3", "只分析前3段"),
                            ("--chunks=2-10", "第2–10段"),
                            ("--chapters=3", "只取前3章"),
                            ("--chapters=10", "只取前10章"),
                            ("--chapters=2-5", "第2–5章"),
                            ("--brief=", "自定义提取意图"),
                        ],
                        &p,
                        true,
                    ));
                    (items, rs, re)
                }
            }
            "reverse" => {
                // /extract reverse [kind] [file] [--chunks=N] [--chapters=N] [--brief=]
                if arg_i == 2 {
                    let p = if tokens.len() >= 3 {
                        tok_prefix(2)
                    } else {
                        String::new()
                    };
                    let (rs, re) = if tokens.len() >= 3 {
                        (tokens[2].start, tokens[2].end.max(cursor))
                    } else {
                        (cursor, cursor)
                    };
                    if p.starts_with('-') {
                        let items = filter_static(
                            &[
                                ("--chunks=1", "只分析前1段"),
                                ("--chunks=3", "只分析前3段"),
                                ("--chunks=2-10", "第2–10段"),
                                ("--chapters=3", "只取前3章"),
                                ("--chapters=10", "只取前10章"),
                                ("--chapters=2-5", "第2–5章"),
                                ("--brief=", "自定义逆向意图"),
                            ],
                            &p,
                            true,
                        );
                        (items, rs, re)
                    } else {
                        let kinds = filter_static(
                            &[
                                ("writing_style", "逆向文风（默认）"),
                                ("outline_master", "逆向总纲→outline_*"),
                                ("master", "总纲别名"),
                                ("outline_volume_chapter", "逆向卷章"),
                                ("vc", "卷章别名"),
                                ("outline_beats", "逆向细纲"),
                                ("beats", "细纲别名"),
                                ("character", "逆向人物"),
                                ("char", "人物别名"),
                                ("shuangdian", "逆向爽点"),
                                ("sd", "爽点别名"),
                                ("custom", "自定义逆向"),
                            ],
                            &p,
                            true,
                        );
                        let novels = extract_novel_items(project_root, extractor_dir, &p);
                        let mut items = kinds;
                        items.extend(novels);
                        (items, rs, re)
                    }
                } else {
                    let p = if arg_i < tokens.len() {
                        tok_prefix(arg_i)
                    } else {
                        String::new()
                    };
                    let (rs, re) = if arg_i < tokens.len() {
                        (tokens[arg_i].start, tokens[arg_i].end.max(cursor))
                    } else {
                        (cursor, cursor)
                    };
                    let mut items = Vec::new();
                    if !p.starts_with('-') {
                        items.extend(extract_novel_items(project_root, extractor_dir, &p));
                    }
                    items.extend(filter_static(
                        &[
                            ("--chunks=1", "只分析前1段"),
                            ("--chunks=3", "只分析前3段"),
                            ("--chunks=2-10", "第2–10段"),
                            ("--chapters=3", "只取前3章"),
                            ("--chapters=10", "只取前10章"),
                            ("--chapters=2-5", "第2–5章"),
                            ("--brief=", "自定义逆向意图"),
                        ],
                        &p,
                        true,
                    ));
                    (items, rs, re)
                }
            }
            "resume" => {
                let p = if tokens.len() >= 3 {
                    tok_prefix(2)
                } else {
                    String::new()
                };
                let items = extract_run_items(project_root, &p);
                let (rs, re) = if tokens.len() >= 3 {
                    (tokens[2].start, tokens[2].end.max(cursor))
                } else {
                    (cursor, cursor)
                };
                (items, rs, re)
            }
            "back" => {
                if arg_i == 2 || (tokens.len() == 2) || (tokens.len() == 3 && cursor <= tokens[2].end) {
                    let p = if tokens.len() >= 3 {
                        tok_prefix(2)
                    } else {
                        String::new()
                    };
                    let items = filter_static(
                        &[
                            ("analyzing", "重跑分段分析"),
                            ("merged", "重跑汇总"),
                            ("audit", "重跑审计"),
                            ("confirm", "回到入库确认"),
                        ],
                        &p,
                        true,
                    );
                    let (rs, re) = if tokens.len() >= 3 {
                        (tokens[2].start, tokens[2].end.max(cursor))
                    } else {
                        (cursor, cursor)
                    };
                    (items, rs, re)
                } else {
                    let p = if tokens.len() >= 4 {
                        tok_prefix(3)
                    } else {
                        String::new()
                    };
                    let items = extract_run_items(project_root, &p);
                    let (rs, re) = if tokens.len() >= 4 {
                        (tokens[3].start, tokens[3].end.max(cursor))
                    } else {
                        (cursor, cursor)
                    };
                    (items, rs, re)
                }
            }
            _ => (Vec::new(), arg_start, arg_end),
        }
    };

    if items.is_empty() {
        return None;
    }
    Some(SuggestResult {
        items,
        replace_range: (rs, re),
    })
}

fn suggest_gc(
    tokens: &[Tok],
    chars: &[char],
    cursor: usize,
    _prefix: &str,
    arg_start: usize,
    arg_end: usize,
    project_root: &std::path::Path,
    extractor_dir: &str,
) -> Option<SuggestResult> {
    let tok_str = |i: usize| -> String {
        tokens
            .get(i)
            .map(|t| chars[t.start..t.end.min(chars.len())].iter().collect())
            .unwrap_or_default()
    };
    let tok_prefix = |i: usize| -> String {
        tokens
            .get(i)
            .map(|t| chars[t.start..cursor.min(t.end)].iter().collect())
            .unwrap_or_default()
    };
    let arg_i = if tokens.len() <= 1 {
        1
    } else if cursor > tokens[tokens.len() - 1].end {
        tokens.len()
    } else {
        tokens
            .iter()
            .position(|t| cursor > t.start && cursor <= t.end)
            .unwrap_or(1)
            .max(1)
    };

    let (items, rs, re) = if arg_i == 1 {
        let p = if tokens.len() >= 2 {
            tok_prefix(1)
        } else {
            String::new()
        };
        let items = filter_static(
            &[
                ("run", "提取并写入全局库"),
                ("resume", "断点续跑（pe/co/wv/cc/sd/vo/ws/fh/pl/all）"),
                ("runs", "列出全局提取记录"),
            ],
            &p,
            true,
        );
        let (rs, re) = if tokens.len() >= 2 {
            (tokens[1].start, tokens[1].end.max(cursor))
        } else {
            (arg_start, arg_end)
        };
        (items, rs, re)
    } else {
        let verb = tok_str(1).to_ascii_lowercase();
        match verb.as_str() {
            "run" => {
                if arg_i == 2 {
                    let p = if tokens.len() >= 3 {
                        tok_prefix(2)
                    } else {
                        String::new()
                    };
                    let (rs, re) = if tokens.len() >= 3 {
                        (tokens[2].start, tokens[2].end.max(cursor))
                    } else {
                        (cursor, cursor)
                    };
                    if p.starts_with('-') {
                        let items = filter_static(
                            &[
                                ("--chapter", "按章切分（默认）"),
                                ("--chapter=3", "按章·前3章"),
                                ("--chapter=2-5", "按章·第2–5章"),
                                ("--chunk", "按 token 装箱切分"),
                                ("--chunk=1", "装箱·前1段"),
                                ("--chunk=2-5", "装箱·第2–5段"),
                                ("--character", "聚焦单角色（人物案例）"),
                                ("--parallel", "全量域级并行（仅 all；默认已开）"),
                                ("--sequential", "全量顺序执行（仅 all）"),
                            ],
                            &p,
                            true,
                        );
                        (items, rs, re)
                    } else {
                        let kinds = filter_static(
                            &[
                                ("pe", "段落效果（默认）"),
                                ("paragraph_effect", "段落效果"),
                                ("co", "章纲技法"),
                                ("chapter_outline", "章纲技法"),
                                ("wv", "世界观"),
                                ("worldview", "世界观"),
                                ("cc", "人物案例"),
                                ("character_case", "人物案例"),
                                ("sd", "爽点技法"),
                                ("sdc", "爽点别名"),
                                ("shuangdian_case", "爽点技法"),
                                ("vo", "卷纲技法"),
                                ("volume_outline", "卷纲技法"),
                                ("ws", "文风技法"),
                                ("wsg", "文风别名"),
                                ("writing_style", "文风技法"),
                                ("fh", "伏笔技法"),
                                ("foreshadowing", "伏笔技法"),
                                ("pl", "剧情循环技法"),
                                ("plot_loop", "剧情循环技法"),
                                ("all", "九类全量提取"),
                                ("全部", "九类全量提取"),
                            ],
                            &p,
                            true,
                        );
                        let novels = extract_novel_items(project_root, extractor_dir, &p);
                        let mut items = kinds;
                        items.extend(novels);
                        (items, rs, re)
                    }
                } else {
                    let p = if arg_i < tokens.len() {
                        tok_prefix(arg_i)
                    } else {
                        String::new()
                    };
                    let (rs, re) = if arg_i < tokens.len() {
                        (tokens[arg_i].start, tokens[arg_i].end.max(cursor))
                    } else {
                        (cursor, cursor)
                    };
                    let mut items = Vec::new();
                    if !p.starts_with('-') {
                        items.extend(extract_novel_items(project_root, extractor_dir, &p));
                    }
                    items.extend(filter_static(
                        &[
                            ("--chapter", "按章切分（默认）"),
                            ("--chapter=3", "按章·前3章"),
                            ("--chapter=2-5", "按章·第2–5章"),
                            ("--chunk", "按 token 装箱切分"),
                            ("--chunk=1", "装箱·前1段"),
                            ("--chunk=2-5", "装箱·第2–5段"),
                            ("--character", "聚焦单角色（人物案例）"),
                            ("--parallel", "全量域级并行（仅 all；默认已开）"),
                            ("--sequential", "全量顺序执行（仅 all）"),
                        ],
                        &p,
                        true,
                    ));
                    (items, rs, re)
                }
            }
            "resume" => {
                let p = if tokens.len() >= 3 {
                    tok_prefix(2)
                } else {
                    String::new()
                };
                let items = extract_run_items(project_root, &p)
                    .into_iter()
                    .filter(|it| {
                        it.insert.starts_with("pe_")
                            || it.insert.starts_with("co_")
                            || it.insert.starts_with("wv_")
                            || it.insert.starts_with("cc_")
                            || it.insert.starts_with("sdc_")
                            || it.insert.starts_with("vo_")
                            || it.insert.starts_with("wsg_")
                            || it.insert.starts_with("fh_")
                            || it.insert.starts_with("all_")
                    })
                    .collect();
                let (rs, re) = if tokens.len() >= 3 {
                    (tokens[2].start, tokens[2].end.max(cursor))
                } else {
                    (cursor, cursor)
                };
                (items, rs, re)
            }
            _ => (Vec::new(), arg_start, arg_end),
        }
    };

    if items.is_empty() {
        return None;
    }
    Some(SuggestResult {
        items,
        replace_range: (rs, re),
    })
}

fn extract_novel_items(
    project_root: &std::path::Path,
    extractor_dir: &str,
    prefix: &str,
) -> Vec<CompletionItem> {
    let dir = match xujing_core::resolve_extractor_root(project_root, extractor_dir) {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    let Ok(list) = xujing_craft::list_extractor_novels(&dir) else {
        return Vec::new();
    };
    list.into_iter()
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?.to_string();
            if filter_prefix(&name, prefix) {
                Some(CompletionItem {
                    label: name.clone(),
                    detail: "参考小说".into(),
                    insert: format!("{name} "),
                })
            } else {
                None
            }
        })
        .take(20)
        .collect()
}

fn extract_run_items(project_root: &std::path::Path, prefix: &str) -> Vec<CompletionItem> {
    let Ok(runs) = xujing_craft::list_extractor_runs(project_root) else {
        return Vec::new();
    };
    runs.into_iter()
        .filter(|r| filter_prefix(&r.id, prefix))
        .take(12)
        .map(|r| {
            let src = std::path::Path::new(&r.source_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&r.source_path);
            CompletionItem {
                label: r.id.clone(),
                detail: format!("{} · {src}", r.stage.as_str()),
                insert: format!("{} ", r.id),
            }
        })
        .collect()
}

/// resume 会话候选：sessions 已最新优先；(id, preview, turns)
/// label=用户输入摘要；insert=完整 session id（内部匹配）。
fn resume_items(sessions: &[(String, String, u32)], prefix: &str) -> Vec<CompletionItem> {
    let prefix_l = prefix.to_ascii_lowercase();
    sessions
        .iter()
        .filter(|(id, preview, _)| {
            prefix_l.is_empty()
                || id.to_ascii_lowercase().starts_with(&prefix_l)
                || preview.to_ascii_lowercase().contains(&prefix_l)
        })
        .take(20)
        .map(|(id, preview, turns)| {
            let label = if preview.is_empty() {
                "（无用户输入）".to_string()
            } else {
                preview.clone()
            };
            CompletionItem {
                label: label.clone(),
                detail: format!("turns={turns}"),
                insert: format!("{id} "),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use xujing_commands::{HelpCommand, ModeCommand, ModelCommand};

    fn cmds() -> CommandRegistry {
        let mut r = CommandRegistry::new();
        r.register(std::sync::Arc::new(HelpCommand));
        r.register(std::sync::Arc::new(ModeCommand));
        r.register(std::sync::Arc::new(ModelCommand));
        r
    }

    #[test]
    fn suggest_command_prefix() {
        let r = cmds();
        let profiles = HashMap::new();
        // dummy conn unused
        let conn = Arc::new(Mutex::new(
            rusqlite::Connection::open_in_memory().unwrap(),
        ));
        let s = suggest(
            "/m",
            2,
            &r,
            &profiles,
            &conn,
            "p",
            &[],
            std::path::Path::new("."),
            "extractor",
        )
        .unwrap();
        let labels: Vec<_> = s.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"/mode"), "got {labels:?}");
        assert!(labels.contains(&"/model"), "got {labels:?}");
        let s2 = suggest(
            "/mo",
            3,
            &r,
            &profiles,
            &conn,
            "p",
            &[],
            std::path::Path::new("."),
            "extractor",
        )
        .unwrap();
        let labels2: Vec<_> = s2.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels2.contains(&"/mode"));
        assert!(labels2.contains(&"/model"));
    }

    #[test]
    fn suggest_gc_run_includes_shuangdian_kinds() {
        let text = "/gc run ";
        let chars: Vec<char> = text.chars().collect();
        let tokens = tokenize(&chars);
        let cursor = text.len();
        let s = suggest_gc(
            &tokens,
            &chars,
            cursor,
            "",
            cursor,
            cursor,
            std::path::Path::new("."),
            "extractor",
        )
        .unwrap();
        let labels: Vec<_> = s.items.iter().map(|i| i.label.as_str()).collect();
        assert!(labels.contains(&"sd"), "got {labels:?}");
        assert!(labels.contains(&"sdc"), "got {labels:?}");
        assert!(labels.contains(&"shuangdian_case"), "got {labels:?}");
        assert!(labels.contains(&"vo"), "got {labels:?}");
        assert!(labels.contains(&"volume_outline"), "got {labels:?}");
        assert!(labels.contains(&"ws"), "got {labels:?}");
        assert!(labels.contains(&"fh"), "got {labels:?}");
        assert!(labels.contains(&"foreshadowing"), "got {labels:?}");
        assert!(labels.contains(&"pl"), "got {labels:?}");
        assert!(labels.contains(&"plot_loop"), "got {labels:?}");
        assert!(labels.contains(&"all"), "got {labels:?}");
    }

    #[test]
    fn popup_height_fits_bordered_rows() {
        // 与 tui 公式一致：visible + 2 边框
        fn popup_h(n: usize) -> u16 {
            let visible = (n.min(5) as u16).max(1);
            visible.saturating_add(2)
        }
        assert_eq!(popup_h(1), 3); // 1 行内容
        assert_eq!(popup_h(2), 4); // 2 行都能露出（旧公式为 3，会裁掉一行）
        assert_eq!(popup_h(5), 7);
    }

    #[test]
    fn ghost_suffix_case() {
        let popup = CompletionPopup {
            items: vec![CompletionItem {
                label: "/model".into(),
                detail: "".into(),
                insert: "/model ".into(),
            }],
            selected: 0,
            replace_range: (0, 3),
        };
        assert_eq!(popup.ghost_suffix("/mo"), "del ");
    }
}
