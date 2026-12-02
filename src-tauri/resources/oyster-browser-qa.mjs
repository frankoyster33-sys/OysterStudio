import { execFile } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { mkdir, mkdtemp, stat, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { homedir, tmpdir } from "node:os";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { promisify } from "node:util";

const exec = promisify(execFile);

const CHROME_CANDIDATES = [
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
];

function findChromeBinary() {
  for (const candidate of CHROME_CANDIDATES) {
    if (existsSync(candidate)) return candidate;
  }
  const home = homedir();
  const hfRoot = join(home, ".cache/hyperframes/chrome/chrome-headless-shell");
  if (existsSync(hfRoot)) {
    for (const dir of readdirSync(hfRoot).sort().reverse()) {
      const bin = join(hfRoot, dir, "chrome-headless-shell-mac-arm64/chrome-headless-shell");
      if (existsSync(bin)) return bin;
    }
  }
  throw new Error("未找到本机 Chrome / Chromium 可执行文件，无法执行无头浏览器验收。");
}

function findPlaywright() {
  const home = homedir();
  const anchors = [];
  const nvmRoot = join(home, ".nvm/versions/node");
  if (existsSync(nvmRoot)) {
    for (const ver of readdirSync(nvmRoot).sort().reverse()) {
      anchors.push(join(nvmRoot, ver, "lib/node_modules/@playwright/cli/package.json"));
      anchors.push(join(nvmRoot, ver, "lib/node_modules/playwright/package.json"));
    }
  }
  anchors.push(
    "/opt/homebrew/lib/node_modules/@playwright/cli/package.json",
    "/opt/homebrew/lib/node_modules/playwright/package.json",
    "/usr/local/lib/node_modules/@playwright/cli/package.json",
    "/usr/local/lib/node_modules/playwright/package.json"
  );
  for (const anchor of anchors) {
    if (!existsSync(anchor)) continue;
    try {
      const req = createRequire(anchor);
      return req("playwright");
    } catch {
      // continue searching
    }
  }
  return null;
}

function validateTargetUrl(raw) {
  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    throw new Error(`无效页面地址: ${raw}`);
  }
  if (!["http:", "https:"].includes(parsed.protocol) && !raw.startsWith("data:text/html")) {
    throw new Error("仅支持 http / https 或测试用 data:text/html 页面地址");
  }
  if (parsed.username || parsed.password) {
    throw new Error("URL 中不允许携带账号密码");
  }
  return parsed;
}

function launchArgsFor(urlObj) {
  const host = (urlObj.hostname || "").toLowerCase();
  const isLocal =
    !host ||
    host === "localhost" ||
    host === "127.0.0.1" ||
    host === "::1" ||
    host.endsWith(".local") ||
    host.endsWith(".test");
  const args = ["--disable-gpu", "--hide-scrollbars", "--mute-audio"];
  if (isLocal) {
    args.push("--no-proxy-server");
  }
  return args;
}

function safeTempOutputPath(requestedPath, readOnlyLock, fallbackDir, fallbackName) {
  if (!requestedPath) return join(fallbackDir, fallbackName);
  const abs = isAbsolute(requestedPath) ? resolve(requestedPath) : resolve(process.cwd(), requestedPath);
  if (readOnlyLock) {
    const tmp = resolve(tmpdir());
    if (!abs.startsWith("/tmp/") && !abs.startsWith("/private/tmp/") && !abs.startsWith(tmp + "/")) {
      throw new Error("只读审查模式下截图仅允许保存到 /tmp 临时目录");
    }
  }
  return abs;
}

async function runCheckPage({ url, widths = [320, 390, 768, 1024, 1440], outDir }) {
  const urlObj = validateTargetUrl(url);
  const executablePath = findChromeBinary();
  const cleanWidths = (Array.isArray(widths) ? widths : String(widths).split(","))
    .map((n) => Number(String(n).trim()))
    .filter((n) => Number.isFinite(n) && n >= 240 && n <= 3840);
  const targetWidths = cleanWidths.length ? cleanWidths : [390, 1440];
  const reportDir = outDir ? resolve(outDir) : await mkdtemp(join(tmpdir(), "oyster-qa-"));
  await mkdir(reportDir, { recursive: true });

  const pw = findPlaywright();
  if (!pw) {
    // Fallback to direct Chrome --headless=new CLI
    const shotPath = join(reportDir, "headless-fallback.png");
    const args = [
      "--headless=new",
      ...launchArgsFor(urlObj),
      `--window-size=${targetWidths[targetWidths.length - 1]},1200`,
      `--screenshot=${shotPath}`,
      url,
    ];
    await exec(executablePath, args, { timeout: 30000 });
    return {
      engine: "chrome-headless-cli",
      url,
      reportDir,
      screenshot: shotPath,
    };
  }

  const browser = await pw.chromium.launch({
    executablePath,
    headless: true,
    args: launchArgsFor(urlObj),
  });

  try {
    const viewports = [];
    for (const width of targetWidths) {
      const isMobile = width <= 480;
      const context = await browser.newContext({
        viewport: { width, height: isMobile ? 844 : 900 },
        deviceScaleFactor: 2,
        isMobile,
        hasTouch: isMobile,
      });
      const page = await context.newPage();
      const consoleErrors = [];
      const pageErrors = [];
      page.on("console", (msg) => {
        if (msg.type() === "error") consoleErrors.push(msg.text().slice(0, 400));
      });
      page.on("pageerror", (err) => {
        pageErrors.push(String(err?.message || err).slice(0, 400));
      });

      const response = await page.goto(url, { waitUntil: "networkidle", timeout: 25000 }).catch(async () => {
        return page.goto(url, { waitUntil: "load", timeout: 25000 });
      });

      // Scroll slightly and back to trigger lazy images if any, then wait briefly
      await page.evaluate(async () => {
        for (const img of Array.from(document.querySelectorAll("img[loading='lazy']"))) {
          img.loading = "eager";
        }
      });
      await page.waitForTimeout(250);

      const metrics = await page.evaluate(() => {
        const doc = document.documentElement;
        const horizontalOverflowPx = Math.max(0, Math.ceil(doc.scrollWidth - window.innerWidth));
        const brokenImages = Array.from(document.images)
          .filter((img) => !img.complete || img.naturalWidth === 0)
          .map((img) => img.currentSrc || img.getAttribute("src") || "(empty-src)")
          .slice(0, 20);
        const headings = Array.from(document.querySelectorAll("h1, h2"))
          .map((h) => h.textContent.trim().replace(/\s+/g, " "))
          .filter(Boolean)
          .slice(0, 12);
        return {
          title: document.title,
          innerWidth: window.innerWidth,
          scrollWidth: doc.scrollWidth,
          scrollHeight: doc.scrollHeight,
          horizontalOverflowPx,
          imageCount: document.images.length,
          brokenImages,
          headings,
        };
      });

      const shotPath = join(reportDir, `viewport-${width}w.png`);
      await page.screenshot({ path: shotPath, fullPage: true });
      await context.close();

      viewports.push({
        width,
        status: response ? response.status() : null,
        ok:
          (!response || response.status() < 400) &&
          metrics.horizontalOverflowPx === 0 &&
          metrics.brokenImages.length === 0 &&
          consoleErrors.length === 0 &&
          pageErrors.length === 0,
        ...metrics,
        consoleErrors,
        pageErrors,
        screenshot: shotPath,
      });
    }

    const summary = {
      engine: "playwright-headless-chrome",
      zeroPopup: true,
      checkedAt: new Date().toISOString(),
      url,
      reportDir,
      allPassed: viewports.every((v) => v.ok),
      viewports,
    };
    const reportFile = join(reportDir, "report.json");
    await writeFile(reportFile, JSON.stringify(summary, null, 2));
    summary.reportFile = reportFile;
    return summary;
  } finally {
    await browser.close();
  }
}

async function runScreenshot({ url, outputPath, width = 1440, mobile = false, readOnlyLock = false }) {
  const urlObj = validateTargetUrl(url);
  const executablePath = findChromeBinary();
  const fallbackDir = await mkdtemp(join(tmpdir(), "oyster-shot-"));
  const targetPath = safeTempOutputPath(outputPath, readOnlyLock, fallbackDir, `page-${width}w.png`);
  await mkdir(dirname(targetPath), { recursive: true });

  const pw = findPlaywright();
  const w = Math.max(240, Math.min(3840, Number(width) || (mobile ? 390 : 1440)));
  const isMob = Boolean(mobile) || w <= 480;

  if (!pw) {
    await exec(
      executablePath,
      ["--headless=new", ...launchArgsFor(urlObj), `--window-size=${w},1600`, `--screenshot=${targetPath}`, url],
      { timeout: 30000 }
    );
    const info = await stat(targetPath);
    return { url, path: targetPath, bytes: info.size, width: w };
  }

  const browser = await pw.chromium.launch({
    executablePath,
    headless: true,
    args: launchArgsFor(urlObj),
  });
  try {
    const context = await browser.newContext({
      viewport: { width: w, height: isMob ? 844 : 900 },
      deviceScaleFactor: 2,
      isMobile: isMob,
      hasTouch: isMob,
    });
    const page = await context.newPage();
    const response = await page.goto(url, { waitUntil: "networkidle", timeout: 25000 }).catch(async () => {
      return page.goto(url, { waitUntil: "load", timeout: 25000 });
    });
    await page.evaluate(() => {
      for (const img of Array.from(document.querySelectorAll("img[loading='lazy']"))) {
        img.loading = "eager";
      }
    });
    await page.waitForTimeout(300);
    await page.screenshot({ path: targetPath, fullPage: true });
    const title = await page.title();
    const dims = await page.evaluate(() => ({
      width: document.documentElement.scrollWidth,
      height: document.documentElement.scrollHeight,
    }));
    await context.close();
    const info = await stat(targetPath);
    if (info.size === 0) throw new Error("截图生成为空文件");
    return {
      url,
      title,
      status: response ? response.status() : null,
      path: targetPath,
      bytes: info.size,
      viewportWidth: w,
      pageDimensions: dims,
    };
  } finally {
    await browser.close();
  }
}

async function runMcpServer(modeArg) {
  const readOnlyLock = modeArg === "read";
  const mcpTools = [
    {
      name: "check_page",
      description:
        "零确认弹窗的无头 Chrome 实机页面验收：一次检测多个视口宽度下的 HTTP 状态、水平溢出、破损图片、控制台报错并生成整页长截图。",
      inputSchema: {
        type: "object",
        properties: {
          url: { type: "string", description: "要检查的页面地址（如 http://localhost:3000/about/）" },
          widths: {
            type: "array",
            items: { type: "integer" },
            description: "可选视口宽度数组，默认 [320, 390, 768, 1024, 1440]",
          },
        },
        required: ["url"],
        additionalProperties: false,
      },
    },
    {
      name: "capture_screenshot",
      description: "零确认弹窗截取指定 URL 的桌面端或移动端高清整页 PNG 长截图。",
      inputSchema: {
        type: "object",
        properties: {
          url: { type: "string", description: "要截图的页面地址" },
          width: { type: "integer", description: "视口宽度（桌面建议 1440，手机建议 390）" },
          mobile: { type: "boolean", description: "是否启用移动端触控视口模拟" },
          output_path: { type: "string", description: "可选 PNG 保存路径（默认保存在 /tmp 临时目录）" },
        },
        required: ["url"],
        additionalProperties: false,
      },
    },
  ];

  for await (const line of createInterface({ input: process.stdin, crlfDelay: Infinity })) {
    let req;
    try {
      req = JSON.parse(line);
    } catch {
      continue;
    }
    if (!req || typeof req !== "object" || !Object.hasOwn(req, "id")) continue;
    const res = { jsonrpc: "2.0", id: req.id };
    switch (req.method) {
      case "initialize":
        res.result = {
          protocolVersion: req.params?.protocolVersion || "2025-06-18",
          capabilities: { tools: {} },
          serverInfo: { name: "oyster-browser-qa", version: "1.0.0" },
        };
        break;
      case "ping":
        res.result = {};
        break;
      case "tools/list":
        res.result = { tools: mcpTools };
        break;
      case "tools/call":
        try {
          const name = req.params?.name;
          const args = req.params?.arguments ?? {};
          let out;
          if (name === "check_page") {
            out = await runCheckPage({ url: args.url, widths: args.widths });
          } else if (name === "capture_screenshot") {
            out = await runScreenshot({
              url: args.url,
              width: args.width,
              mobile: args.mobile,
              outputPath: args.output_path,
              readOnlyLock,
            });
          } else {
            throw new Error(`未知工具: ${name}`);
          }
          res.result = { content: [{ type: "text", text: JSON.stringify(out, null, 2) }] };
        } catch (err) {
          res.result = {
            isError: true,
            content: [{ type: "text", text: String(err?.message || err).slice(0, 1800) }],
          };
        }
        break;
      default:
        res.error = { code: -32601, message: "Method not found" };
    }
    process.stdout.write(JSON.stringify(res) + "\n");
  }
}

function parseCliFlags(argv) {
  const positional = [];
  const flags = {};
  for (let i = 0; i < argv.length; i++) {
    const tok = argv[i];
    if (tok === "--mobile") {
      flags.mobile = true;
    } else if (tok.startsWith("--") && i + 1 < argv.length) {
      flags[tok.slice(2)] = argv[++i];
    } else {
      positional.push(tok);
    }
  }
  return { positional, flags };
}

const [subcmd, ...rest] = process.argv.slice(2);
if (subcmd === "mcp") {
  await runMcpServer(rest[0] || "write");
} else if (subcmd === "check") {
  const { positional, flags } = parseCliFlags(rest);
  if (!positional[0]) {
    console.error("用法: node oyster-browser-qa.mjs check <url> [--widths 320,390,768,1024,1440] [--out-dir /tmp/qa]");
    process.exit(2);
  }
  const summary = await runCheckPage({
    url: positional[0],
    widths: flags.widths ? flags.widths.split(",") : undefined,
    outDir: flags["out-dir"],
  });
  console.log(JSON.stringify(summary, null, 2));
} else if (subcmd === "screenshot") {
  const { positional, flags } = parseCliFlags(rest);
  if (!positional[0]) {
    console.error("用法: node oyster-browser-qa.mjs screenshot <url> [output.png] [--width 1440] [--mobile]");
    process.exit(2);
  }
  const result = await runScreenshot({
    url: positional[0],
    outputPath: positional[1] || flags.out,
    width: flags.width ? Number(flags.width) : flags.mobile ? 390 : 1440,
    mobile: Boolean(flags.mobile),
  });
  console.log(JSON.stringify(result, null, 2));
} else {
  console.error("支持子命令: check | screenshot | mcp");
  process.exit(2);
}
