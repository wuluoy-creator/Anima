type RenderTodosInput = {
  version: 1;
  todos: { text: string; done: boolean }[];
};

type RenderTodosOutput = {
  version: 1;
  markdown: string;
};

function renderTodos(inputJson: string): string {
  const { todos } = JSON.parse(inputJson) as RenderTodosInput;
  const markdown = todos
    .map(({ text, done }) => {
      const label = text
        .replace(/[\x00-\x1f\x7f-\x9f\u2028\u2029]+/g, " ")
        .trim()
        // CommonMark treats escaped ASCII punctuation as literal text.
        .replace(/[\x21-\x2f\x3a-\x40\x5b-\x60\x7b-\x7e]/g, "\\$&");
      return `- [${done ? "x" : " "}] ${label}\n`;
    })
    .join("");

  const output: RenderTodosOutput = { version: 1, markdown };
  return JSON.stringify(output);
}
