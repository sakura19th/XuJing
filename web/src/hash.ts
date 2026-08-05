import type { Selection } from "./types";
import {
  isGlobalCraftDomain,
  type GlobalCraftDomain,
} from "./globalCraftDomains";

export function parseHash(): Selection {
  const raw = location.hash.replace(/^#\/?/, "");
  if (!raw || raw === "settings") {
    if (raw === "settings") return { kind: "settings" };
    return { kind: "none" };
  }
  const parts = raw.split("/");
  if (parts[0] === "output" && parts[1]) {
    return { kind: "output", id: decodeURIComponent(parts[1]) };
  }
  if (parts[0] === "session" && parts[1]) {
    return { kind: "session", id: decodeURIComponent(parts[1]) };
  }
  if (parts[0] === "chapter" && parts[1]) {
    return { kind: "chapter", id: decodeURIComponent(parts[1]) };
  }
  if (parts[0] === "db" && parts[1] && parts[2]) {
    return {
      kind: "db",
      table: decodeURIComponent(parts[1]),
      id: decodeURIComponent(parts[2]),
    };
  }
  if (parts[0] === "settings") return { kind: "settings" };
  if (parts[0] === "compare") {
    if (parts[1]) {
      return { kind: "compare", runId: decodeURIComponent(parts[1]) };
    }
    return { kind: "compare" };
  }
  if (parts[0] === "global") {
    return parseGlobalHash(parts.slice(1));
  }
  return { kind: "none" };
}

function parseGlobalHash(parts: string[]): Selection {
  const defaultDomain: GlobalCraftDomain = "paragraph_effect";
  if (parts.length === 0 || !parts[0]) {
    return { kind: "global", domain: defaultDomain };
  }
  const a = decodeURIComponent(parts[0]);
  if (isGlobalCraftDomain(a)) {
    if (parts[1]) {
      return {
        kind: "global",
        domain: a,
        id: decodeURIComponent(parts[1]),
      };
    }
    return { kind: "global", domain: a };
  }
  // 兼容旧 hash：#/global/{effectId}
  return { kind: "global", domain: defaultDomain, id: a };
}

export function setHash(sel: Selection) {
  let next = "#/";
  switch (sel.kind) {
    case "output":
      next = `#/output/${encodeURIComponent(sel.id)}`;
      break;
    case "session":
      next = `#/session/${encodeURIComponent(sel.id)}`;
      break;
    case "chapter":
      next = `#/chapter/${encodeURIComponent(sel.id)}`;
      break;
    case "db":
      next = `#/db/${encodeURIComponent(sel.table)}/${encodeURIComponent(sel.id)}`;
      break;
    case "settings":
      next = "#/settings";
      break;
    case "compare":
      next = sel.runId
        ? `#/compare/${encodeURIComponent(sel.runId)}`
        : "#/compare";
      break;
    case "global":
      next = sel.id
        ? `#/global/${encodeURIComponent(sel.domain)}/${encodeURIComponent(sel.id)}`
        : `#/global/${encodeURIComponent(sel.domain)}`;
      break;
    default:
      next = "#/";
  }
  if (location.hash !== next) {
    location.hash = next;
  }
}
