//! StubProvider：无 API key 时流式吐假叙事；支持简易 tool_calls 两轮。

use crate::{
    ChatMessage, LlmCompleteResult, LlmError, LlmProvider, LlmRequest, LlmStream, LlmStreamEvent,
    Role, ToolCall, ToolCallFunction,
};
use async_trait::async_trait;
use futures::stream;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct StubProvider {
    name: String,
    /// 下一轮若带 tools 且尚未发过 tool_call，则先返回 tool_call。
    pending_tool_round: AtomicBool,
}

impl StubProvider {
    pub fn new() -> Self {
        Self {
            name: "stub".into(),
            pending_tool_round: AtomicBool::new(true),
        }
    }
}

impl Default for StubProvider {
    fn default() -> Self {
        Self::new()
    }
}

fn wants_db_query(messages: &[ChatMessage]) -> bool {
    messages.iter().rev().any(|m| {
        m.role == Role::User
            && (m.content.contains("查库")
                || m.content.contains("查询")
                || m.content.contains("总纲")
                || m.content.contains("大纲")
                || m.content.contains("设定")
                || m.content.contains("db_query"))
    })
}

fn last_user(messages: &[ChatMessage]) -> &str {
    messages
        .iter()
        .rev()
        .find(|m| m.role == Role::User)
        .map(|m| m.content.as_str())
        .unwrap_or("……")
}

fn stub_narrative(messages: &[ChatMessage]) -> String {
    let user = last_user(messages);
    format!(
        "【虚静·Stub】夜色如墨。\n\n你说：「{user}」\n\n风过庭前，灯火微颤，故事就此展开。"
    )
}

fn stub_db_query_call() -> ToolCall {
    ToolCall {
        id: "stub_call_1".into(),
        r#type: "function".into(),
        function: ToolCallFunction {
            name: "db_query".into(),
            arguments: r#"{"scope":"summary","query":""}"#.into(),
        },
    }
}

fn should_emit_tool_call(request: &LlmRequest, pending: &AtomicBool) -> bool {
    let has_tools = request
        .tools
        .as_ref()
        .map(|t| !t.is_empty())
        .unwrap_or(false);
    let already_got_tool = request.messages.iter().any(|m| m.role == Role::Tool);
    has_tools
        && !already_got_tool
        && wants_db_query(&request.messages)
        && pending.swap(false, Ordering::SeqCst)
}

#[async_trait]
impl LlmProvider for StubProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn complete(&self, request: &LlmRequest) -> Result<LlmCompleteResult, LlmError> {
        let last = request
            .messages
            .last()
            .map(|m| m.content.as_str())
            .unwrap_or("");
        let all = request
            .messages
            .iter()
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");

        // 模型对照台：汇总横评（多候选）或单篇回退
        if all.contains("模型横评审计官") {
            let multi = all.contains("候选2") || all.contains("index=1");
            let content = if multi {
                r#"{"best_index":0,"ranking":[0,1],"verdict":"Stub横评：候选1略优，短句更干净。","candidates":[{"index":0,"overall":8,"scores":{"语言质感":8,"叙事节奏":7,"画面构建":7,"人物与对白":7,"读者代入感":7,"抗AI味":8},"strengths":["短句可读"],"weaknesses":["略平"],"comment":"候选1可用。"},{"index":1,"overall":7,"scores":{"语言质感":7,"叙事节奏":7,"画面构建":7,"人物与对白":6,"读者代入感":7,"抗AI味":7},"strengths":["完整"],"weaknesses":["略散"],"comment":"候选2次之。"}]}"#
                    .to_string()
            } else {
                r#"{"best_index":0,"ranking":[0],"verdict":"Stub横评：仅一篇。","candidates":[{"index":0,"overall":7,"scores":{"语言质感":7,"叙事节奏":7,"画面构建":7,"人物与对白":6,"读者代入感":7,"抗AI味":7},"strengths":["短句可读"],"weaknesses":["略平"],"comment":"Stub横评：整体可用。"}]}"#
                    .to_string()
            };
            return Ok(LlmCompleteResult {
                content,
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }

        // 阶段2 / 提取：返回最小 JSON。
        if last.contains("state_changes") || last.contains("状态变更") {
            return Ok(LlmCompleteResult {
                content: r#"{"changes":[{"entity":"character","action":"update","summary":"stub: 无明显状态变更","payload":{}}]}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        // Goal 主模型：计划 / 验收
        if last.contains("制定可执行 checklist")
            || last.contains("goal_plan")
            || (last.contains("capability") && last.contains("checklist") && last.contains("items"))
        {
            return Ok(LlmCompleteResult {
                content: r#"{"items":[{"id":"1","title":"推进建设定","capability":"worldbuild.progress","thread":"worldbuild"},{"id":"2","title":"推进大纲","capability":"outline.progress","thread":"outline"},{"id":"3","title":"大纲审计","capability":"outline.audit","thread":"outline"},{"id":"4","title":"冻结核","capability":"outline.progress","thread":"outline"},{"id":"5","title":"写第1章","capability":"body.set_chapter","thread":"body","chapter_no":1},{"id":"6","title":"审计第1章","capability":"body.audit","thread":"body","chapter_no":1}]}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("终局验收")
            || last.contains("decision") && last.contains("complete") && last.contains("checklist")
            || last.contains("Goal 是否完成")
        {
            return Ok(LlmCompleteResult {
                content: r#"{"decision":"complete","gap":"","new_items":[]}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        // 大纲三技法 stub（须先于通用 StyleProfile / prompt_block 匹配）
        if last.contains("总纲技法")
            || last.contains("MasterOutlineProfile")
            || last.contains("总纲审计")
            || (last.contains("structure_patterns") && last.contains("cast_distribution"))
        {
            if last.contains("审计官") || last.contains("suggest_pass") {
                return Ok(LlmCompleteResult {
                    content: r#"{"overall":8,"suggest_pass":true,"scores":{"结局先定":8,"主旨映射":8,"起承转合":8,"角色配额":7,"剧情占比":7,"档案完备":8},"hard_fails":[],"strengths":["三幕完整"],"fix_actions":[],"comment":"Stub总纲审计通过"}"#.into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                });
            }
            if last.contains("抽样") || last.contains("匿名总纲卡") {
                return Ok(LlmCompleteResult {
                    content: r#"{"title":"匿名总纲卡","summary":"甲在某处立人设后经加压、中点伪败，终局回扣主旨","ending_type":"圆满","theme":"通过成长探讨代价","acts":{"act1":"立人设","act2":"加压","act3":"收束"},"qichengzhuanhe":{"起":"立人设","承":"加压","转":"伪败","合":"回扣"},"cast_quota":{"important":4},"plot_type_check":{"mainline":"60%"}}"#.into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                });
            }
            return Ok(LlmCompleteResult {
                content: r#"{"one_liner":"Stub·总纲三幕清晰","style_path":"总纲·结构驱动型","core":{"one_liner_formula":"主语+冲突+结局倾向","theme_formula":"通过成长探讨代价传达选择","ending_types":["圆满","悲剧","开放"],"ending_do":["先定结局"],"ending_dont":["事后补结局"]},"route":{"event_driven":"事件推进为主","character_driven":"弧光驱动","market_driven":"平台节奏","switch_rules":["中盘可切"]},"conflicts":{"internal":"自我怀疑","interpersonal":"盟友张力","external":"势力压迫","examples":["甲与乙因信息差冲突"]},"structure_patterns":{"three_act_ratio":"25/50/25","nodes":["开场钩子","激励事件","中点","核心挫败","高潮","结局回扣"],"qichengzhuanhe":{"起":"立人设","承":"加压与盟友","转":"中点伪胜/伪败","合":"高潮回扣","do":["合须回扣主旨"],"dont":["转无代价"]},"optional_skeletons":[]},"cast_distribution":{"protagonist":1,"important_support_range":"3-6","minor_support_range":"6-12","recurring_antagonists":"1-2","passerby_policy":"出场即任务","new_important_per_volume_cap":3,"strong_link_mix":{"互补":"30%","羁绊":"30%","信息差":"20%","情感负债":"20%"}},"plot_type_mix":{"mainline":"50-60%","subplot":"15%","world":"10%","arc":"10%","faction":"10%","romance":"5%","do":["主线过半"],"dont":["支线喧宾"]},"callback_foreshadow_policy":{"long_span":"跨卷","echo_per_volume_min":1,"notes":["每卷至少一回声"]},"hard_rules_usage":{"do":["硬规则可注入"],"dont":["静默破规"]},"do":["先定结局与主旨"],"dont":["专名入库"],"taboos":["禁止专名","禁止具体剧情梗"],"prompt_block":"先定结局类型与主旨公式；按25/50/25三幕与起承转合推进；重要配角3–6；每卷至少一远景回声；禁止专名。","examples":[]}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("卷章大纲")
            || last.contains("VolumeChapterOutlineProfile")
            || last.contains("unit_cycle_10")
        {
            if last.contains("审计官") || last.contains("suggest_pass") {
                return Ok(LlmCompleteResult {
                    content: r#"{"overall":8,"suggest_pass":true,"scores":{"三要素":8,"因果链":8,"十章单元":7,"情绪波":7,"角色出场":7,"剧情占比":7,"callback":7,"档案完备":8},"hard_fails":[],"strengths":["三要素齐全"],"fix_actions":[],"comment":"Stub卷章审计通过"}"#.into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                });
            }
            if last.contains("抽样") || last.contains("匿名章纲") {
                return Ok(LlmCompleteResult {
                    content: r#"{"title":"匿名章纲切片","chapters":[{"no":1,"core_event":"甲遇阻","emotion_arc":"压→小胜","ending_hook":"门外有声","conflict_type":"打脸","cast":["甲","乙"],"callback":false}],"unit_phase":"爆发","emotion_wave":"升","plot_type_check":{},"callback_check":{}}"#.into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                });
            }
            return Ok(LlmCompleteResult {
                content: r#"{"one_liner":"Stub·卷章十单元清晰","style_path":"卷章·单元节奏型","volume_rules":{"qichengzhuanhe":{"起":"本卷冲突引入","承":"加压/换地图","转":"卷中反转","合":"卷末兑现+下卷钩子"},"conflict_independence":"每卷独立核心冲突","stage_goals":"卷末状态跃迁","word_bands":"0-10万/20-80万/80万+","map_change_timing":"承段","conflict_close_max_chapters":5,"open_over_10_red":true},"chapter_card_rules":{"required":["core_event","emotion_arc","ending_hook"],"hook_max_chars":15,"causal_from_prev":true},"unit_cycle_10":{"pattern":"1-3爆发/4-6加压/7-9反转/10爽点+钩子","big_twist_rate_target":0.8},"emotion_curve":{"shape":"波浪","forbid":["长段纯高","长段纯低"]},"cast_appearance":{"protagonist_every_chapter":true,"important_onstage_cap":2,"minor_per_chapter_avg":"1-2","major_vs_minor_curve":{"前":"少","中":"密","后":"精"},"spotlight_gap":"3-5章","avoid_steal_streak":2,"antagonist_rhythm":"压制→露面→对决"},"callback_frequency":{"near":"1-2次/2-4章","mid":"2-3次/5-8章","far":"3-5次/10-15章","explicit_callback_every_n":3,"reappear_cap":"8章"},"plot_type_ratios":{"slap":"20%","upgrade":"15%","gain":"15%","mystery":"10%","emotion":"10%","faction":"10%","daily":"10%","info":"10%","platform_tags":["快读"],"do":[],"dont":[]},"hook_patterns":["章末未决信息"],"shuangdian_placement":["单元第10章"],"do":["冲突≤5章闭环"],"dont":["超10章未闭环"],"taboos":["禁止专名"],"prompt_block":"每卷独立起承转合；章卡三要素；10章单元；主角必出；callback 按近中远景间隔；禁止专名。","examples":[]}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("细纲技法")
            || last.contains("BeatsOutlineProfile")
            || last.contains("qichengzhuanhe_in_chapter")
            || last.contains("beat_functions")
        {
            if last.contains("审计官") || last.contains("suggest_pass") {
                return Ok(LlmCompleteResult {
                    content: r#"{"overall":8,"suggest_pass":true,"scores":{"功能占比":8,"章内起承转合":8,"角色在场":7,"callback":7,"节奏因果":7,"档案完备":8,"信息保真":8},"hard_fails":[],"strengths":["功能占比合规"],"fix_actions":[],"comment":"Stub细纲审计通过"}"#.into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                });
            }
            if last.contains("抽样") || last.contains("匿名细纲") || last.contains("匿名 beats") {
                return Ok(LlmCompleteResult {
                    content: r#"{"title":"匿名细纲","beats":[{"no":1,"function":"hook","summary":"甲入场","dialogue":"","description_focus":"空间","pace":"快","word_estimate":200,"emotion_beat":"紧","foreshadow_action":"无","cast":["甲"]}],"function_ratio_check":{},"qichengzhuanhe_check":{},"pace_check":{}}"#.into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                });
            }
            return Ok(LlmCompleteResult {
                content: r#"{"one_liner":"Stub·细纲场景功能清晰","style_path":"细纲·场景功能型","beats_per_chapter":{"min":3,"max":5,"head_tail_hook":true},"beat_functions":{"plot_advance":"30-40%","character":"20-30%","foreshadow":"10-15%","shuangdian":"15-25%","pace_relief":"5-10%"},"qichengzhuanhe_in_chapter":{"起":"开场钩子","承":"加压/信息","转":"反转或兑现","合":"章末钩子","do":[],"dont":[]},"fields":{"function":"必填","summary":"100字内","dialogue":"可空","description_focus":"环境/动作","pace":"快|中|慢","word_estimate":"估字","emotion_beat":"情绪点","foreshadow_action":"埋设|回声|回收|无","cause":"前提因可空"},"cast_on_beat":{"max_onstage":4,"protagonist_absent_ok_when":"信息投放","major_drives_conflict":true,"minor_reacts":true},"callback_on_beat":{"actions":["埋设","回声","回收"],"same_chapter_overload":false,"notes":[]},"dialogue_vs_description":{"dialogue_ratio_hint":"按文风","rules":[]},"pace_mix":{"fast":"40%","mid":"40%","slow":"20%","forbid":["三连慢","无因果然后串联"]},"information_fidelity":{"hard_rules":"beat内新规则/数值原值进summary","unwritten_value_rule":"缺省处占位标注禁止自造","causal_required":"死亡/失败/反转须有前置因","tone_dual":"系统文本与主角吐槽分轨"},"do":["3-5 beats"],"dont":["纯说明文"],"taboos":["禁止专名","禁止AI自造数值","禁止抹平因果链"],"prompt_block":"每章3–5 beat；功能占比对齐；章内起承转合；标注埋设/回声/回收；禁止三连慢。设定保真：规则数值原值交付，缺省占位不可自造；转折须有前置因；系统与吐槽分轨。","examples":[]}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("爽点技法")
            || last.contains("extractor_shuangdian")
            || last.contains("density_rules")
                && last.contains("platform_targets")
                && last.contains("advanced_gates")
            || (last.contains("rhythm_patterns") && last.contains("type_mix"))
        {
            if last.contains("审计") || last.contains("suggest_pass") || last.contains("hard_fails")
            {
                return Ok(LlmCompleteResult {
                    content: r#"{"pass":true,"score_total":8,"tracks":{"archive":{"score":8,"notes":[]},"structure":{"score":8,"notes":[]},"de_proper":{"score":9,"notes":[]}},"hard_fails":[],"revise_hints":[]}"#.into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                });
            }
            if last.contains("抽样") || last.contains("落地卡") {
                return Ok(LlmCompleteResult {
                    content: r#"{"sample_summary":"抑扬交替、章末留钩","density_ok":true,"rhythm_used":["扬-抑-扬"],"types_used":["打脸","升级"],"opening_ok":true,"hook_ok":true,"checklist_hits":["密度带","抑扬","章末钩子"],"gates_ok":true,"gaps":[],"prompt_ok":true}"#.into(),
                    tool_calls: vec![],
                    finish_reason: Some("stop".into()),
                });
            }
            return Ok(LlmCompleteResult {
                content: r#"{"one_liner":"Stub·抑扬密度可控","style_path":"爽点·节奏驱动型","dimensions":{"D1_contrast":{"ideal":"中强","do":[],"dont":[]},"D2_density":{"ideal":"2.5-4.0/千字","do":[],"dont":[]},"D3_type_diversity":{"ideal":"主类型40-50%","do":[],"dont":[]},"D4_emotion_rhythm":{"ideal":"波浪","do":[],"dont":[]},"D5_expect":{"ideal":"章末钩子","do":[],"dont":[]},"D6_immersion":{"ideal":"处境共鸣","do":[],"dont":[]},"D7_reward":{"ideal":"即时延迟交错","do":[],"dont":[]},"D8_opening":{"ideal":"300字冲突","do":[],"dont":[]},"D9_innovation":{"ideal":"陈旧度<25%","do":[],"dont":[]},"D10_endurance":{"ideal":"无真空无过载","do":[],"dont":[]},"D11_resonance":{"ideal":"多角色同步","do":[],"dont":[]},"D12_value_fit":{"ideal":"内求≥20%","do":[],"dont":[]}},"density_rules":{"per_1k_chars":"2.5-4.0","small_mid_big":"5:2:1","vacuum_chapters":"连续≥3章过低=黄灯","overload_chapters":"连续≥3章过密=麻木","notes":[]},"rhythm_patterns":{"preferred":["扬-抑-扬"],"do":["抑够再扬"],"dont":["无抑硬扬"]},"type_mix":{"primary_share":"40-50%","types":["打脸","升级","获得","碾压"],"alternate_rule":"同类型连续>3次风险","do":[],"dont":[]},"expect_hooks":{"chapter_end_required":true,"short_mid_long":"短/中/长","recycle_window":"短1-3章","do":[],"dont":[]},"opening_rules":{"first_300_conflict":true,"golden_chapters":"前3-5章粗任务","first_shuangdian_chars":{"fanqie":"1000-1500","qidian":"≤3000"},"do":[],"dont":[]},"advanced_gates":{"stale_ratio_warn":"25%","hate_patterns":["降智反派","纯光环"],"inner_seek_min":"20%","do":[],"dont":[]},"platform_targets":{"fanqie":{"first_cheat":"≤800字","first_shuang":"≤1000-1500字","per_shuang_chars":"1500-2000"},"qidian":{"first_cheat":"≤1500字","first_shuang":"≤3000字","per_shuang_chars":"2500-3500"},"notes":[]},"do":["抑够再扬","章末钩子"],"dont":["连续无爽点","降智反派"],"taboos":["禁止专名"],"prompt_block":"对齐平台密度带；章末钩子必填；抑够再扬；主爽点类型不过半；同类型连续≤3；连续≥3章无爽点标黄；开篇300字内冲突；内求型≥20%；禁止降智反派与纯光环兑现。"}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("叙事技法")
            || last.contains("craft_type")
            || last.contains("\"crafts\"")
            || last.contains("提炼可复用")
            || last.contains("文风汇总")
            || last.contains("可入库的叙事技法")
            || last.contains("StyleProfile")
            || last.contains("prompt_block")
            || last.contains("合并为一份完整")
        {
            return Ok(LlmCompleteResult {
                content: r#"{"one_liner":"Stub·克制感官短句","style_path":"克制留白型","top_dimensions":["语言质感","叙事节奏","画面构建"],"dimensions":[{"name":"语言质感","summary":"短句为主，感官定调","metrics":{"avg_sentence_chars":12},"examples":["甲把杯子放下。","风从门缝挤进来。"],"tags":["克制"],"do":["用可感细节"],"dont":["堆砌抽象词"],"confidence":"高"},{"name":"叙事节奏","summary":"冲突短句对切","metrics":{},"examples":["「走。」乙说。"],"tags":["节奏"],"do":["信息后接反应"],"dont":["段末总结"],"confidence":"中"},{"name":"画面构建","summary":"少而准的空间锚点","metrics":{},"examples":["灯在头顶嗡一声。"],"tags":["白描"],"do":["一处光一处声"],"dont":["全景清单"],"confidence":"中"},{"name":"人物塑造","summary":"用小动作代替长心理","metrics":{},"examples":["甲抠着杯沿。"],"tags":["动作"],"do":["重复小动作"],"dont":["大段独白"],"confidence":"中"},{"name":"情感调动","summary":"情绪外化到物件","metrics":{},"examples":["雨越下越密。"],"tags":["外化"],"do":["环境呼应情绪"],"dont":["直说难过"],"confidence":"中"},{"name":"创新辨识度","summary":"克制中偶发锋利比喻","metrics":{},"examples":["沉默像未干的漆。"],"tags":["点到为止"],"do":["一章最多一记巧喻"],"dont":["连珠妙语"],"confidence":"低"},{"name":"主角配角配比","summary":"主视角落点清晰","metrics":{},"examples":["乙只回了半句。"],"tags":["主次"],"do":["配角短答"],"dont":["抢戏长辩"],"confidence":"中"},{"name":"视角运用","summary":"贴近主角感官","metrics":{},"examples":["甲听见楼板的回声。"],"tags":["受限"],"do":["只写可知信息"],"dont":["上帝全知跳切"],"confidence":"中"},{"name":"时间与过渡","summary":"用物件/光线换场","metrics":{},"examples":["灯灭了，走廊还在。"],"tags":["换场"],"do":["用动作过渡"],"dont":["明示时间跳"],"confidence":"中"}],"do":["具体感官","短句冲突","章末留钩"],"dont":["空泛抒情","专名剧透"],"taboos":["禁止原作专名","禁止复述具体剧情梗"],"prompt_block":"用短句与可感细节定调；冲突段短句对切；情绪外化到物件与光线；禁止空泛抒情与可识别专名。"}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("细纲")
            || last.contains("结构化细纲")
            || last.contains("beats")
        {
            return Ok(LlmCompleteResult {
                content: r#"{"title":"Stub章","summary":"主角进入场景，与对手短暂对峙后离开并留下悬念。","beats":[{"order":1,"type":"DESC","what":"进入空间","purpose":"定调"},{"order":2,"type":"DIALOGUE","what":"短问答","purpose":"冲突"},{"order":3,"type":"TRANS","what":"离开","purpose":"钩子"}],"emotion_arc":["静","紧","收"],"hook":"门外有未说完的话","approx_chars":800}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("文风审计官")
            || last.contains("suggest_pass")
            || last.contains("hard_fails")
            || last.contains("严格")
                && last.contains("仿写")
        {
            return Ok(LlmCompleteResult {
                content: r#"{"overall":7,"suggest_pass":true,"scores":{"语言质感":7,"叙事节奏":7,"画面构建":7,"人物塑造写法":6,"情感调动":7,"视角与过渡":7,"do_dont遵守":7,"照抄规避":9},"hard_fails":[],"strengths":["短句节奏贴近"],"fix_actions":["再压对话长度"],"comment":"Stub审计：整体可用，建议通过。"}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("文风修订")
            || last.contains("修订 StyleProfile")
            || last.contains("根据审计评分报告")
        {
            return Ok(LlmCompleteResult {
                content: r#"{"one_liner":"Stub·修订后更短更冷","style_path":"克制留白型","top_dimensions":["语言质感","叙事节奏","画面构建"],"dimensions":[{"name":"语言质感","summary":"进一步压缩修饰","metrics":{"avg_sentence_chars":10},"examples":["甲点头。","灯灭。"],"tags":["更冷"],"do":["能删则删"],"dont":["形容词堆"],"confidence":"高"}],"do":["更短","更冷"],"dont":["解释情绪"],"taboos":["禁止专名"],"prompt_block":"句子再短一档；只留动作与一处感官。"}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("仿写作者")
            || last.contains("仅依据细纲")
            || last.contains("写一章正文")
        {
            return Ok(LlmCompleteResult {
                content: "甲推开门。灯在头顶嗡一声。\n「你来晚了。」乙说。\n甲没有接话，只把湿外套挂上。走廊很长，风从门缝挤进来。\n门外还有脚步声，停在第三级台阶。".into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }
        if last.contains("九维")
            || last.contains("文风提取")
            || last.contains("dimensions")
            || last.contains("分析第")
            || last.contains("匿名风格范例")
        {
            return Ok(LlmCompleteResult {
                content: r#"{"chunk_index":0,"one_liner":"Stub·克制感官短句","style_path":"克制留白型","dimensions":[{"name":"语言质感","summary":"短句为主","metrics":{"avg_sentence_chars":12},"examples":["甲停住脚步。","灯灭了。"],"tags":["克制"],"do":["用具体感官"],"dont":["空泛抒情"],"confidence":"中"},{"name":"叙事节奏","summary":"冲突短切","metrics":{},"examples":["「走。」"],"tags":["节奏"],"do":["对切"],"dont":["总结"],"confidence":"中"},{"name":"画面构建","summary":"少锚点","metrics":{},"examples":["一盏灯。"],"tags":["白描"],"do":["一光一声"],"dont":["清单"],"confidence":"中"},{"name":"人物塑造","summary":"小动作","metrics":{},"examples":["抠杯沿。"],"tags":["动作"],"do":["重复动作"],"dont":["长独白"],"confidence":"中"},{"name":"情感调动","summary":"外化","metrics":{},"examples":["雨更密。"],"tags":["外化"],"do":["环境呼应"],"dont":["直说"],"confidence":"中"},{"name":"创新辨识度","summary":"偶发巧喻","metrics":{},"examples":["沉默像未干的漆。"],"tags":["点到"],"do":["一记巧喻"],"dont":["连珠"],"confidence":"低"},{"name":"主角配角配比","summary":"主视角","metrics":{},"examples":["乙只回半句。"],"tags":["主次"],"do":["配角短"],"dont":["抢戏"],"confidence":"中"},{"name":"视角运用","summary":"受限","metrics":{},"examples":["甲听见回声。"],"tags":["受限"],"do":["可知信息"],"dont":["全知"],"confidence":"中"},{"name":"时间与过渡","summary":"物件换场","metrics":{},"examples":["灯灭，走廊还在。"],"tags":["换场"],"do":["动作过渡"],"dont":["明示时间"],"confidence":"中"}],"do":["具体感官"],"dont":["空泛抒情"],"taboos":["禁止专名"]}"#.into(),
                tool_calls: vec![],
                finish_reason: Some("stop".into()),
            });
        }

        if should_emit_tool_call(&request, &self.pending_tool_round) {
            return Ok(LlmCompleteResult {
                content: String::new(),
                tool_calls: vec![stub_db_query_call()],
                finish_reason: Some("tool_calls".into()),
            });
        }

        Ok(LlmCompleteResult {
            content: stub_narrative(&request.messages),
            tool_calls: vec![],
            finish_reason: Some("stop".into()),
        })
    }

    async fn stream(&self, request: &LlmRequest) -> Result<LlmStream, LlmError> {
        if should_emit_tool_call(&request, &self.pending_tool_round) {
            let call = stub_db_query_call();
            let events = vec![
                Ok(LlmStreamEvent::ToolCallDelta {
                    index: 0,
                    id: Some(call.id.clone()),
                    name: Some(call.function.name.clone()),
                    arguments: Some(call.function.arguments.clone()),
                }),
                Ok(LlmStreamEvent::Finished {
                    finish_reason: Some("tool_calls".into()),
                }),
            ];
            return Ok(Box::pin(stream::iter(events)));
        }

        let text = stub_narrative(&request.messages);
        let mut events: Vec<Result<LlmStreamEvent, LlmError>> = text
            .chars()
            .collect::<Vec<_>>()
            .chunks(4)
            .map(|c| {
                Ok(LlmStreamEvent::ContentDelta {
                    text: c.iter().collect(),
                })
            })
            .collect();
        events.push(Ok(LlmStreamEvent::Finished {
            finish_reason: Some("stop".into()),
        }));
        Ok(Box::pin(stream::iter(events)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ToolCallAssembler, ToolSpec};
    use futures::StreamExt;

    #[tokio::test]
    async fn stub_streams_chunks() {
        let p = StubProvider::new();
        let req = LlmRequest::simple(vec![ChatMessage::user("向前走")], "stub", true);
        let mut s = p.stream(&req).await.expect("stream");
        let mut n = 0;
        let mut acc = String::new();
        while let Some(ev) = s.next().await {
            match ev.expect("event") {
                LlmStreamEvent::ContentDelta { text } => {
                    acc.push_str(&text);
                    n += 1;
                }
                LlmStreamEvent::Finished { .. } => break,
                _ => {}
            }
        }
        assert!(n > 1, "expected multiple chunks, got {n}");
        assert!(acc.contains("Stub"));
    }

    #[tokio::test]
    async fn stub_complete_state_extract() {
        let p = StubProvider::new();
        let req = LlmRequest::simple(
            vec![ChatMessage::user("请输出 state_changes JSON")],
            "stub",
            false,
        );
        let text = p.complete(&req).await.expect("complete");
        assert!(text.content.contains("changes"));
    }

    #[tokio::test]
    async fn stub_tool_call_then_final() {
        let p = StubProvider::new();
        let tools = vec![ToolSpec::function(
            "db_query",
            "查询",
            serde_json::json!({"type":"object","properties":{}}),
        )];
        let mut req = LlmRequest::simple(
            vec![ChatMessage::user("请查库里的总纲")],
            "stub",
            false,
        );
        req.tools = Some(tools.clone());
        let r1 = p.complete(&req).await.expect("r1");
        assert!(r1.has_tool_calls());
        assert_eq!(r1.tool_calls[0].function.name, "db_query");

        let messages = vec![
            ChatMessage::user("请查库里的总纲"),
            ChatMessage::assistant_tool_calls("", r1.tool_calls.clone()),
            ChatMessage::tool(
                "stub_call_1",
                "db_query",
                "调用了 db_query · summary：场景 []；角色 []",
            ),
        ];
        let mut req2 = LlmRequest::simple(messages, "stub", false);
        req2.tools = Some(tools);
        let r2 = p.complete(&req2).await.expect("r2");
        assert!(!r2.has_tool_calls());
        assert!(r2.content.contains("Stub"));
    }

    #[tokio::test]
    async fn stub_stream_emits_tool_then_narrative_after_tool_msg() {
        let p = StubProvider::new();
        let tools = vec![ToolSpec::function(
            "db_query",
            "查询",
            serde_json::json!({"type":"object","properties":{}}),
        )];
        let mut req = LlmRequest::simple(
            vec![ChatMessage::user("请查库里的总纲")],
            "stub",
            true,
        );
        req.tools = Some(tools.clone());
        let mut s = p.stream(&req).await.expect("stream1");
        let mut asm = ToolCallAssembler::new();
        let mut saw_finished = false;
        while let Some(ev) = s.next().await {
            match ev.expect("ev") {
                LlmStreamEvent::ToolCallDelta {
                    index,
                    id,
                    name,
                    arguments,
                } => asm.push(index, id, name, arguments),
                LlmStreamEvent::Finished { .. } => {
                    saw_finished = true;
                    break;
                }
                LlmStreamEvent::ContentDelta { .. } => panic!("expected tool first"),
                LlmStreamEvent::ReasoningDelta { .. } => {}
            }
        }
        assert!(saw_finished);
        let calls = asm.finish();
        assert_eq!(calls[0].function.name, "db_query");

        let messages = vec![
            ChatMessage::user("请查库里的总纲"),
            ChatMessage::assistant_tool_calls("", calls),
            ChatMessage::tool("stub_call_1", "db_query", "ok"),
        ];
        let mut req2 = LlmRequest::simple(messages, "stub", true);
        req2.tools = Some(tools);
        let mut s2 = p.stream(&req2).await.expect("stream2");
        let mut acc = String::new();
        while let Some(ev) = s2.next().await {
            match ev.expect("ev2") {
                LlmStreamEvent::ContentDelta { text } => acc.push_str(&text),
                LlmStreamEvent::Finished { .. } => break,
                LlmStreamEvent::ToolCallDelta { .. } => panic!("no more tools"),
                LlmStreamEvent::ReasoningDelta { .. } => {}
            }
        }
        assert!(acc.contains("Stub"));
    }
}
