const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const test = require("node:test");
const { createContext, Script } = require("node:vm");

const script = new Script(readFileSync(join(__dirname, "../dist/render_todos.js"), "utf8"), {
  filename: "render_todos.js",
});
const context = createContext(Object.create(null), {
  codeGeneration: { strings: false, wasm: false },
});
script.runInContext(context);

function render(todos) {
  return JSON.parse(context.renderTodos(JSON.stringify({ version: 1, todos })));
}

test("exposes a global function from a classic script and renders the v1 Chinese sample", () => {
  assert.equal(typeof context.renderTodos, "function");
  assert.equal(
    context.renderTodos('{"version":1,"todos":[{"text":"准备议程","done":false}]}'),
    '{"version":1,"markdown":"- [ ] 准备议程\\n"}',
  );
});

test("renders checked and unchecked items in order", () => {
  assert.deepEqual(render([
    { text: "Draft agenda", done: true },
    { text: "Send agenda", done: false },
  ]), {
    version: 1,
    markdown: "- [x] Draft agenda\n- [ ] Send agenda\n",
  });
});

test("returns empty Markdown for an empty list", () => {
  assert.deepEqual(render([]), { version: 1, markdown: "" });
});

test("renders Markdown, HTML, entities and bare URLs as literal text", () => {
  const text = "**重点** ![图](#附件) <b>标签</b> &lt; `代码` ~~删除~~ | \\ https://example.invalid";
  assert.deepEqual(render([{ text, done: false }]), {
    version: 1,
    markdown:
      String.raw`- [ ] \*\*重点\*\* \!\[图\]\(\#附件\) \<b\>标签\<\/b\> \&lt\; \`代码\` \~\~删除\~\~ \| \\ https\:\/\/example\.invalid` + "\n",
  });
});

test("keeps control characters and Unicode line separators from adding Markdown lines", () => {
  assert.deepEqual(render([
    { text: "\t  第一行\r\n- [x] 第二行\u2028# 标题\u2029> 引用\u0085段落\0末尾\x1f\x7f\t  ", done: false },
    { text: "下一项", done: true },
  ]), {
    version: 1,
    markdown: "- [ ] 第一行 \\- \\[x\\] 第二行 \\# 标题 \\> 引用 段落 末尾\n- [x] 下一项\n",
  });
});
