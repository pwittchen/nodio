import { describe, expect, it } from "vitest";
import { EditorState } from "@codemirror/state";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { ensureSyntaxTree } from "@codemirror/language";
import { emojiFor, emojiQuery, filterEmoji, inCode, loadEmoji, parseEmoji } from "./emoji";

describe("emojiQuery", () => {
  it("opens on : after a boundary with two characters", () => {
    expect(emojiQuery(":sm")).toBe("sm");
    expect(emojiQuery("hello :tada")).toBe("tada");
    expect(emojiQuery("(:+1")).toBe("+1");
    expect(emojiQuery("- [ ] :rock")).toBe("rock");
  });
  it("stays closed for times, URLs, emoticons and short queries", () => {
    expect(emojiQuery("at 12:30")).toBeNull();
    expect(emojiQuery("http://ex")).toBeNull();
    expect(emojiQuery("a:bc")).toBeNull();
    expect(emojiQuery("ok :D")).toBeNull();
    expect(emojiQuery("ok :-)")).toBeNull();
    expect(emojiQuery("ok :s")).toBeNull();
    expect(emojiQuery("ok :30")).toBeNull();
    expect(emojiQuery("ok :sm ile")).toBeNull();
  });
  it("lists everything when opened explicitly", () => {
    expect(emojiQuery("hi :", true)).toBe("");
    expect(emojiQuery("hi :s", true)).toBe("s");
  });
});

describe("filterEmoji", () => {
  const all = parseEmoji(
    ["😄\tsmile\thappy joy", "😺\tsmiley_cat\tcat face", "👍\t+1 thumbsup\tapprove ok", "🎉\ttada\thooray party", "😼\tsmirk_cat\tcat"].join("\n"),
  );
  const codes = (q: string) => filterEmoji(q, all).map((m) => m.code);
  it("ranks exact, prefix, word, keyword, then substring", () => {
    expect(codes("smile")).toEqual(["smile", "smiley_cat"]);
    expect(codes("cat")).toEqual(["smiley_cat", "smirk_cat"]);
    expect(codes("party")).toEqual(["tada"]);
    expect(codes("ile")).toEqual(["smile", "smiley_cat"]);
  });
  it("shows the shortcode that matched", () => {
    expect(filterEmoji("thumb", all)).toEqual([{ emoji: "👍", code: "thumbsup" }]);
    expect(filterEmoji("+1", all)).toEqual([{ emoji: "👍", code: "+1" }]);
  });
  it("is case-insensitive and limited", () => {
    expect(codes("TADA")).toEqual(["tada"]);
    expect(filterEmoji("", all, 2)).toHaveLength(2);
  });
  it("finds a shortcode exactly", () => {
    expect(emojiFor("Tada", all)).toBe("🎉");
    expect(emojiFor("tad", all)).toBeNull();
  });
});

describe("emoji data", () => {
  it("loads the gemoji set", async () => {
    const all = await loadEmoji();
    expect(all.length).toBeGreaterThan(1500);
    expect(emojiFor("+1", all)).toBe("👍");
    expect(emojiFor("heart", all)).toBe("❤️");
    expect(filterEmoji("rocket", all)[0]).toEqual({ emoji: "🚀", code: "rocket" });
  });
});

describe("inCode", () => {
  const state = (doc: string) => {
    const s = EditorState.create({ doc, extensions: markdown({ base: markdownLanguage }) });
    ensureSyntaxTree(s, s.doc.length);
    return s;
  };
  it("is true in inline code and fences only", () => {
    const s = state("text `a :sm` x\n\n```\n:sm\n```\n");
    expect(inCode(s, s.doc.toString().indexOf(":sm") + 3)).toBe(true);
    expect(inCode(s, s.doc.toString().lastIndexOf(":sm") + 3)).toBe(true);
    expect(inCode(s, 3)).toBe(false);
  });
});
