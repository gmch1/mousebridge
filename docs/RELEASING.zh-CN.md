# 发布 MouseBridge

[English](RELEASING.md) | 简体中文

## Sparkle 更新接入（开发中）

开发分支已集成 Sparkle 2.9.4，在菜单栏提供“检查更新…”和“自动检查更新”，默认每天
检查一次；下载和安装仍由用户在 Sparkle 窗口中确认。`v0.2.4` 不包含更新功能，首次使用
更新功能的版本仍需手动安装。

应用内的 `SUPublicEDKey` 与 GitHub Actions secret `SPARKLE_PRIVATE_KEY` 配对，后者
保存 base64 编码的 Ed25519 seed。私钥不进入源码、命令行参数或 Release 附件；不要重新
生成或替换它，否则已安装客户端无法验证后续更新。

`scripts/generate-appcast.sh <archive.zip> <https-download-prefix/>` 使用 Sparkle 官方工具
生成并验证归档及清单签名，并检查下载 URL、长度、构建号、版本和最低系统要求与应用包
一致。常规 CI 验证这条链路，但不会发布或更新下载源。

**尚未接通分发：**当前源码仓库为私有仓库，应用无法匿名读取其 Release。必须先确定
可访问的更新分发源，配置 `SUFeedURL`、安装包地址及发布流程，再发布包含更新功能的
版本。不能把 GitHub 访问令牌写入应用。发布时必须先上传版本化安装包，再更新滚动清单，
并保证 `CFBundleVersion` 单调递增。

发布流水线由语义化版本 tag 触发。Tag 必须与 `Info.plist` 中的
`CFBundleShortVersionString` 完全一致。

## 预发布版本

没有 Apple 签名 secrets 时，流水线会构建 ad-hoc 签名压缩包，并发布为 GitHub
Pre-release：

```bash
git tag -a v0.2.1 -m "MouseBridge v0.2.1"
git push origin v0.2.1
```

## 签名并公证的正式版本

推送 tag 前，在 GitHub Actions 仓库设置中配置：

- `APPLE_CERTIFICATE_P12`：Developer ID Application `.p12` 的 Base64 内容
- `APPLE_CERTIFICATE_PASSWORD`：`.p12` 密码
- `KEYCHAIN_PASSWORD`：可选的 CI 临时钥匙串密码
- `APPLE_API_KEY_P8`：App Store Connect API 私钥的 Base64 内容
- `APPLE_API_KEY_ID`：App Store Connect API Key ID
- `APPLE_API_ISSUER_ID`：App Store Connect API Issuer ID

全部必要 secrets 可用时，流水线会把证书导入临时钥匙串，应用 hardened Developer ID
签名，提交 Apple 公证，装订公证票据，然后发布普通 GitHub Release。

每个版本包含应用 ZIP 和 SHA-256 校验文件。版本校验、测试、签名、公证或打包任一步骤
失败时，Release 都不会创建。

应用 ZIP 还必须包含 GPL-3.0、上游许可证与 NOTICE、版权信息和对应源码获取方式。
GitHub 会在同一 tag 的二进制文件旁提供自动生成的源码归档。

## 重试已有标签的发布

如果 tag 流水线未创建 Release，可从默认分支手动触发发布，继续构建已有标签的源码：

```bash
gh workflow run release.yml --ref main -f tag=v0.2.3
```

手动发布会校验 tag 与检出的 `Info.plist` 一致，不移动标签。构建、签名、公证、打包和
Release 上传仍必须成功。Actions artifact 只是一份可选 CI 备份；其存储配额不足不会阻止
上传 Release 附件。已存在的 Release 不会被此工作流覆盖。
