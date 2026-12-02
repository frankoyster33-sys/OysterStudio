# OysterStudio

OysterStudio 是一个 macOS 桌面工作台，通过本机 Antigravity 和 Codex CLI 在指定项目目录里协作。它支持按角色配置模型、派发任务、切换工作目录，以及为 Git 项目创建独立工作树。

## 构建

需要 macOS、Xcode Command Line Tools、Node.js、npm 和 Rust。

```sh
npm ci
npm run build:app
```

构建产物位于 `src-tauri/target/release/bundle/macos/`。开发模式可运行 `npm run tauri -- dev`。

## 使用

打开应用后，先在「引擎与本机工具」确认至少一个 CLI 可运行，然后选择实际的项目目录。应用使用各 CLI 自己的登录状态。需要共享技能时，可在设置里指定一份准备好的本地技能目录。

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml
```
