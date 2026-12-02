import { execFile } from "node:child_process";
import { mkdtemp, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { createInterface } from "node:readline";
import { promisify } from "node:util";

const [browser, spaceName] = process.argv.slice(2);
if (!browser || !isAbsolute(browser) || !spaceName) throw Error("缺少本轮 Ego Lite 配置");
const exec = promisify(execFile);
const prefix = "OYSTER_EGO_RESULT ";
let spaceId = null;
let handedOff = false;

const string = (description, maxLength) => ({ type: "string", description, minLength: 1, maxLength });
const target = string("从本轮页面快照取得的元素引用，例如 @12，或明确的页面选择器。", 500);
const tools = {
  open_page: {
    description: "在本轮独立 Space 打开明确指定的网页并读取当前状态。",
    properties: { url: string("http 或 https 页面地址。也支持本地测试用的 data:text/html。", 16000) },
    action: "await page.goto(input.url, { timeout: 16000 });",
    needsState: true,
  },
  page_state: {
    description: "读取本轮页面的标题、地址和可见内容快照。",
    properties: {},
    action: "",
    needsState: true,
  },
  click: {
    description: "点击本轮页面的一项可见控件，并读取点击后的页面状态。",
    properties: { target },
    action: 'await page.click(input.target, { label: "Activate requested page control" });',
    needsState: true,
  },
  fill: {
    description: "填写本轮页面的指定字段并复查状态。由用户完成登录和验证码。",
    properties: { target, text: string("用户授权填写的值。", 16000) },
    action: "await page.fill(input.target, input.text);",
    needsState: true,
  },
  press_key: {
    description: "在本轮页面的指定控件按键并复查状态。",
    properties: { target, key: { type: "string", enum: ["Enter", "Escape", "Tab", "ArrowDown", "ArrowUp", "Space"] } },
    action: "await page.press(input.target, input.key);",
    needsState: true,
  },
  screenshot: {
    description: "截取本轮页面，在本机临时目录返回生成的 PNG 文件路径。",
    properties: {},
    action: "await page.screenshot({ path: input.output }); result.path = input.output;",
  },
  hand_off: {
    description: "把本轮 Space 交给用户处理登录、验证码或浏览器权限。",
    properties: {},
    action: "await task.handOff();",
  },
  finish: {
    description: "结束本轮 Space。只有用户要求保留当前页面时使用 keep_page。",
    properties: { keep_page: { type: "boolean" } },
    action: 'await task.finish({ keep: input.keep_page ? ["p1"] : [] });',
  },
};

function validate(tool, input) {
  if (typeof input !== "object" || input === null || Array.isArray(input)) throw Error("参数必须是对象");
  for (const key of Object.keys(input)) {
    if (!Object.hasOwn(tool.properties, key)) throw Error("未知参数 " + key);
  }
  for (const [key, schema] of Object.entries(tool.properties)) {
    const value = input[key];
    if (typeof value !== schema.type ||
        (schema.minLength && value.length < schema.minLength) ||
        (schema.maxLength && value.length > schema.maxLength) ||
        (schema.enum && !schema.enum.includes(value))) {
      throw Error("无效参数 " + key);
    }
  }
}

async function callTool(name, args) {
  if (!Object.hasOwn(tools, name)) throw Error("未知 Ego Lite 操作");
  if (handedOff) throw Error("本轮 Space 已交给用户。请等用户确认后继续。");
  const tool = tools[name];
  validate(tool, args);
  if (name === "open_page") {
    const url = new URL(args.url);
    if ((!["http:", "https:"].includes(url.protocol) && !args.url.startsWith("data:text/html")) ||
        url.username || url.password) {
      throw Error("请选择普通网页地址");
    }
  } else if (spaceId === null) {
    throw Error("请先用 open_page 打开本轮网页");
  }
  const input = { ...args };
  if (name === "screenshot") {
    input.output = join(await mkdtemp(join(tmpdir(), "oyster-ego-")), "page.png");
  }
  // User-provided values are JSON arguments. All browser instructions come from the table above.
  const script = `
    const input = ${JSON.stringify(input)};
    let id = ${JSON.stringify(spaceId)};
    const prefix = ${JSON.stringify(prefix)};
    try {
      const task = await taskSpace(id ?? ${JSON.stringify(spaceName)});
      id = task.spaceId;
      const page = task.page("p1");
      const result = { spaceId: id };
      ${tool.action}
      ${tool.needsState ? `
        result.title = await page.title();
        result.url = (await page.url()).slice(0, 2000);
        const snapshot = await page.snapshot();
        result.snapshot = (typeof snapshot === "string" ? snapshot : JSON.stringify(snapshot)).slice(0, 24000);
      ` : ""}
      console.log(prefix + JSON.stringify({ id, result }));
    } catch (error) {
      console.log(prefix + JSON.stringify({ id, error: String(error.message || error).slice(0, 1800) }));
    }
  `;
  const reply = await exec(browser, ["nodejs", "-e", script], { timeout: 28000, maxBuffer: 512 * 1024 });
  const line = (reply.stdout + "\n" + reply.stderr).split("\n").find((part) => part.startsWith(prefix));
  if (!line) throw Error("Ego Lite 未返回操作结果");
  const output = JSON.parse(line.slice(prefix.length));
  if (Number.isSafeInteger(output.id)) spaceId = output.id;
  if (output.error) throw Error(output.error);
  if (name === "hand_off") handedOff = true;
  if (name === "finish") spaceId = null;
  if (name === "screenshot" && (await stat(input.output)).size === 0) throw Error("截图文件为空");
  return output.result;
}

for await (const line of createInterface({ input: process.stdin, crlfDelay: Infinity })) {
  let request;
  try {
    request = JSON.parse(line);
  } catch {
    continue;
  }
  if (!request || typeof request !== "object" || !Object.hasOwn(request, "id")) continue;
  const response = { jsonrpc: "2.0", id: request.id };
  switch (request.method) {
    case "initialize":
      response.result = {
        protocolVersion: request.params?.protocolVersion || "2025-06-18",
        capabilities: { tools: {} },
        serverInfo: { name: "oyster-ego-browser", version: "1.0.0" },
      };
      break;
    case "ping":
      response.result = {};
      break;
    case "tools/list":
      response.result = { tools: Object.entries(tools).map(([name, tool]) => ({
        name,
        description: tool.description,
        inputSchema: {
          type: "object",
          properties: tool.properties,
          required: Object.keys(tool.properties),
          additionalProperties: false,
        },
      })) };
      break;
    case "tools/call":
      try {
        const result = await callTool(request.params?.name, request.params?.arguments ?? {});
        response.result = { content: [{ type: "text", text: JSON.stringify(result) }] };
      } catch (error) {
        const detail = (error.stderr || error.message || String(error)).trim().slice(-1800);
        response.result = { isError: true, content: [{ type: "text", text: detail }] };
      }
      break;
    default:
      response.error = { code: -32601, message: "Method not found" };
  }
  process.stdout.write(JSON.stringify(response) + "\n");
}
