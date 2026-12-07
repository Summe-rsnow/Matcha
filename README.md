<div align="center">

<img src="assets/logo.svg" alt="Matcha Logo" width="104" />

# Matcha

**轻量纯净原生在线漫画与轻小说阅读器**

基于 **Rust + [NSH](https://github.com/longbridge/nsh) + [Bento](https://github.com/Summe-rsnow/Bento)** 构建，纯原生渲染，无广告、无 JavaScript 运行时开销。

<p>
  <a href="https://github.com/Summe-rsnow/Matcha/releases"><img src="https://img.shields.io/github/v/release/Summe-rsnow/Matcha?style=flat-square&label=Release&color=10b981" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/Rust-2024-orange?style=flat-square&logo=rust" alt="Rust 2024" />
  <img src="https://img.shields.io/badge/Platform-Windows-0ea5e9?style=flat-square&logo=windows" alt="Platform Windows" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-146c2e?style=flat-square" alt="License Apache-2.0" /></a>
</p>

<p>
  <a href="https://github.com/Summe-rsnow/Matcha/releases">下载 Release</a> ·
  <a href="https://github.com/Summe-rsnow/Bento#-家族工具集">Bento 家族工具集</a>
</p>

</div>

---

## ✨ 核心特性

- **双通道在线漫画 & 轻小说源**：接入 CopyManga 双通道协议（6 节点热漫高速镜像直连 + 官方 API v3 轻小说/榜单通道 + Web AES-128-CBC 降级），内置 45 秒节点健康熔断与自动切换。
- **完整在线浏览体验**：顶部一键切换「漫画 / 轻小说」与全站搜索；侧边栏支持 **发现首页 / 分类筛选 / 排行榜 / 本地书架 / 阅读历史 / 设置**。
- **本地书架与一键追更**：免登录即可本地 `redb` 收藏与记录阅读进度，支持一键检查书架追更并以红点 `有更新` 徽章提醒。
- **沉浸式漫画 & 轻小说阅读器**：
  - 漫画阅读器支持条漫滚动、单页/双页/RTL 翻页、缩放、N+3 图片预加载与完整键盘控制。
  - 轻小说阅读器支持原生 GPU 合成驱动的**左右平移（Slide）**、**覆盖翻页（Cover，带阴影）**、**淡入淡出（Fade）**与**上下滚动**，桌面单/双栏切换、5 套护眼主题、字号/行距/页边距调节、内联插图全屏灯箱预览以及纯 Rust 词组优先**繁转简**。
- **内置网络工具箱**：支持自定义 API/网页域名预设、大陆/海外 CDN 线路切换、HTTP / SOCKS5 代理配置及一键并发节点测速。

---

## 🚀 快速开始

```bash
nsh run                        # 运行开发版
nsh check && nsh test          # 检查与测试
nsh package --target windows   # 打包 Windows 发行版
```

---

## 📄 开源协议

[Apache License 2.0](LICENSE) · 属于 [Bento 家族工具集](https://github.com/Summe-rsnow/Bento#-家族工具集)
