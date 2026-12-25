<div align="center">

<img src="assets/logo.svg" alt="Matcha Logo" width="104" />

# Matcha

**轻量纯净原生在线漫画与轻小说阅读器**

基于 **Rust + [NSH](https://github.com/longbridge/nsh) `0.11.0` + [Bento](https://github.com/Summe-rsnow/Bento) `v2.2.1` + [Mochi](https://github.com/Summe-rsnow/Mochi) `v2.2.1`** 构建，纯原生渲染，无广告、无 JavaScript 运行时开销。

<p>
  <a href="https://github.com/Summe-rsnow/Matcha/releases"><img src="https://img.shields.io/github/v/release/Summe-rsnow/Matcha?style=flat-square&label=Release&color=10b981" alt="Latest Release" /></a>
  <img src="https://img.shields.io/badge/Rust-2024-orange?style=flat-square&logo=rust" alt="Rust 2024" />
  <img src="https://img.shields.io/badge/NSH-0.11.0-6366f1?style=flat-square" alt="NSH 0.11.0" />
  <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20Android%2013%2B-0ea5e9?style=flat-square" alt="Platform Windows | Android 13+" />
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-146c2e?style=flat-square" alt="License Apache-2.0" /></a>
</p>

<p>
  <a href="https://github.com/Summe-rsnow/Matcha/releases">下载 Release</a> ·
  <a href="https://github.com/Summe-rsnow/Bento#-家族工具集">Bento 家族工具集</a>
</p>

</div>

---

## ✨ 核心特性

- **跨平台原生体验（Windows 10+ & Android 13+）**：桌面端提供隐藏标题栏 + 208px 侧边栏、可视化快捷键录制/解绑、鼠标侧键返回与系统托盘；移动端（`minSdk = 33` / `arm64-v8a`）提供精简顶栏、原生 `NavStack` 封面共享转场与预测性返回、底部抽屉筛选/操作、自动显隐悬浮底栏以及系统分享直达搜索。
- **双通道在线漫画 & 轻小说源**：接入 CopyManga 双通道协议（6 节点热漫高速镜像直连 + 官方 API v3 轻小说/榜单通道 + Web AES-128-CBC 降级），内置 45 秒节点健康熔断与自动切换。
- **完整在线浏览、搜索历史与自适应网格**：支持「漫画 / 轻小说」切换、发现页 3:4 封面推荐轮播、分类筛选（边缘渐隐横向条）、排行榜、全站搜索与本地 `redb` **搜索历史**（去重 / 上限 20 / 单删 / 清空）；虚拟化列表支持网格 / 列表双视图及**小 / 大卡片预设**（手机 3/2 列，平板宽屏自动扩列）。
- **本地书架、追更与三层缓存**：免登录即可本地 `redb` 收藏与记录阅读进度，一键检查追更并以 `有更新` 徽章提醒；内置 API / 封面 / 内容三层磁盘 LRU 缓存与活跃封面租约防闪烁保护。
- **按作品分组的离线下载**：支持多章节批量勾选/区间选择下载、并发数调节、暂停/恢复/重试、系统下载进度通知以及离线优先阅读（目录结构兼容 Mango）。
- **沉浸式漫画 & 轻小说阅读器**：
  - 漫画阅读器支持条漫滚动、单页/双页/RTL 跟手弹簧翻页、屏幕方向锁定、缩放平移、长按保存原图、底部时间/电量状态栏、智能预加载与完整键鼠/触控操作。
  - 轻小说阅读器支持原生 GPU 合成驱动的**左右平移（Slide）**、**覆盖翻页（Cover，带阴影）**、**淡入淡出（Fade）**与**上下滚动**，桌面单/双栏切换、5 套护眼主题、字号/行距/水平与垂直页边距/段间距调节、内联插图全屏灯箱预览以及纯 Rust 词组优先**繁转简**。
- **动态主题色、动效与网络工具箱**：支持 **跟随系统强调色（Android 13+ Material You 动态取色）** + 6 套预设与自定义 `#RRGGBB`、3 态动效偏好（跟随系统 / 完整 / 减弱）、可选触感震动开关、设置页内「关于」；内置一键并发节点测速、大陆/海外 CDN 线路切换及 HTTP / SOCKS5 代理配置。

---

## 🚀 快速开始

```bash
nsh run                        # 运行桌面开发版
nsh run --target android       # 运行 Android 开发版
nsh check && nsh test          # 检查与测试
nsh package --target windows   # 打包 Windows 发行版
nsh package --target android   # 打包 Android APK 发行版
```

---

## 📄 开源协议

[Apache License 2.0](LICENSE) · 属于 [Bento 家族工具集](https://github.com/Summe-rsnow/Bento#-家族工具集)
