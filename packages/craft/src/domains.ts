import {
  DOMAIN_CHAPTER_OUTLINE,
  DOMAIN_CHARACTER_CASE,
  DOMAIN_FORESHADOWING,
  DOMAIN_PARAGRAPH_EFFECT,
  DOMAIN_PLOT_LOOP,
  DOMAIN_SHUANGDIAN,
  DOMAIN_VOLUME_OUTLINE,
  DOMAIN_WORLDVIEW,
  DOMAIN_WRITING_STYLE,
  KNOWN_GLOBAL_CRAFT_DOMAINS,
} from '@xujing/db';

/** Extractor domain list (9). */
export const EXTRACT_DOMAINS = [
  DOMAIN_PARAGRAPH_EFFECT,
  DOMAIN_CHAPTER_OUTLINE,
  DOMAIN_WORLDVIEW,
  DOMAIN_CHARACTER_CASE,
  DOMAIN_SHUANGDIAN,
  DOMAIN_VOLUME_OUTLINE,
  DOMAIN_WRITING_STYLE,
  DOMAIN_FORESHADOWING,
  DOMAIN_PLOT_LOOP,
] as const;

export type ExtractDomain = (typeof EXTRACT_DOMAINS)[number];

export function isExtractDomain(d: string): d is ExtractDomain {
  return (EXTRACT_DOMAINS as readonly string[]).includes(d);
}

/** Map domain → project crafts_* table (fallback crafts_custom). */
export function projectCraftTable(domain: string): string {
  switch (domain) {
    case DOMAIN_WRITING_STYLE:
      return 'crafts_writing_styles';
    case DOMAIN_SHUANGDIAN:
      return 'crafts_shuangdian';
    case DOMAIN_CHARACTER_CASE:
      return 'crafts_character';
    case DOMAIN_FORESHADOWING:
      return 'crafts_foreshadowing';
    case DOMAIN_CHAPTER_OUTLINE:
      return 'crafts_outline_beats';
    case DOMAIN_VOLUME_OUTLINE:
      return 'crafts_outline_volume_chapter';
    case DOMAIN_WORLDVIEW:
    case DOMAIN_PARAGRAPH_EFFECT:
    case DOMAIN_PLOT_LOOP:
    default:
      return 'crafts_custom';
  }
}

export { KNOWN_GLOBAL_CRAFT_DOMAINS };
