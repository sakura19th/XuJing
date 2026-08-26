export type GlobalCraftDomain =
  | "paragraph_effect"
  | "chapter_outline"
  | "worldview"
  | "character_case"
  | "shuangdian"
  | "volume_outline"
  | "writing_style"
  | "foreshadowing"
  | "plot_loop";

export const GLOBAL_CRAFT_ENTRIES: {
  domain: GlobalCraftDomain;
  label: string;
  hint: string;
}[] = [
  {
    domain: "paragraph_effect",
    label: "段落效果",
    hint: "段级叙事功能卡；可智能合并。CLI：/gc run pe",
  },
  {
    domain: "chapter_outline",
    label: "章纲技法",
    hint: "章主旨/内容类型与写法卡；可智能合并。CLI：/gc run co",
  },
  {
    domain: "worldview",
    label: "世界观",
    hint: "一书一卡设定骨架；按 tag 浏览，不智能合并。CLI：/gc run wv",
  },
  {
    domain: "character_case",
    label: "人物案例",
    hint: "去专名类型化角色卡；variants 为发展历程阶段。CLI：/gc run cc",
  },
  {
    domain: "shuangdian",
    label: "爽点技法",
    hint: "按类型归并的去专名爽点卡；variants 为同型不同实现。CLI：/gc run sd",
  },
  {
    domain: "volume_outline",
    label: "卷纲技法",
    hint: "卷结构/节奏/冲突组织/铺垫兑现的去专名卷结构卡；同族并卡 6-10 张。CLI：/gc run vo",
  },
  {
    domain: "writing_style",
    label: "文风技法",
    hint: "一书一文风九维指纹卡；不智能合并。CLI：/gc run ws",
  },
  {
    domain: "foreshadowing",
    label: "伏笔技法",
    hint: "埋设/回声/回收节奏卡；同族并卡 6-10 张。CLI：/gc run fh",
  },
  {
    domain: "plot_loop",
    label: "剧情循环技法",
    hint: "循环单元/螺旋上升/噱头看点翻新的去专名循环结构卡；同族并卡 6-10 张。CLI：/gc run pl",
  },
];

export function isGlobalCraftDomain(s: string): s is GlobalCraftDomain {
  return GLOBAL_CRAFT_ENTRIES.some((e) => e.domain === s);
}

export function globalCraftLabel(domain: GlobalCraftDomain): string {
  return GLOBAL_CRAFT_ENTRIES.find((e) => e.domain === domain)?.label ?? domain;
}

const GLOBAL_CRAFT_CLI_SHORT: Record<GlobalCraftDomain, string> = {
  paragraph_effect: "pe",
  chapter_outline: "co",
  worldview: "wv",
  character_case: "cc",
  shuangdian: "sd",
  volume_outline: "vo",
  writing_style: "ws",
  foreshadowing: "fh",
  plot_loop: "pl",
};

export function globalCraftCliShort(domain: GlobalCraftDomain): string {
  return GLOBAL_CRAFT_CLI_SHORT[domain];
}
