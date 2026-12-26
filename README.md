# OPNsense VC100 (`os-vc100` + `vc100-opn-ui`)

将 CAPWAP 无线控制器 [VC100](https://hub.docker.com/r/joaoeraphaela624/vc100) 原生集成至 **OPNsense 26.7+（FreeBSD 15.x）** 的官方规范插件与零依赖 Rust UI 融合引擎。

- **上游核心**：对接原作者 Docker Hub [`joaoeraphaela624/vc100`](https://hub.docker.com/r/joaoeraphaela624/vc100)。
- **仓库边界**：本仓库仅存放 OPNsense 适配插件、Rust 融合引擎与高可用模板，不包含上游核心源码、运行数据库、密钥或原厂备份。

## 核心特性

1. **原生 OPNsense MVC 插件（`os-vc100`）**
   - 完整实现 Model / Controllers / View / Menu / ACL / `actions_vc100.conf` / `plugins.inc.d` / `rc.d/vc100` / `loader.conf.d/vc100.conf`（开机自动加载 `linux64.ko`）。
   - 左侧菜单「服务 → VC100」一键直达，与 OPNsense 26.7 认证及 CSRF 深度集成。
   - **原生双库分离存储**：`AC_DATA_DIR=/var/db/vc100`（纯配置库与证书直落盘），`AC_HISTORY_DIR=/var/run/vc100-mem`（高频采样、事件与漫游 `history.db` 写入内存盘，按 tmpfs 大小自动限制 `AC_HISTORY_MAX_MB`）。
2. **零依赖纯 Rust 引擎（`vc100-opn-ui`，~565 KB 全静态 `musl`）**
   - 原生单行 8 项顶栏（含 AP / 设备 / 系统下拉，系统菜单包含「固件升级」），无缝融合原版控制台全部 13 个功能页（支持官方 `.bin` / `.zip` 离线固件升级与 **64 MiB 大包直传**，超限明确返回 `413` JSON）。
   - 移动端竖屏自适应（仅等比缩放全网雷达图 SVG，其余文字卡片保持手机原生比例）。
   - **主路由 1 秒实时无线流量采样（`/api/v1/live-traffic`）**：联合 `/api/v1/clients`、`arp -an`、`ndp -an`（支持 Wi-Fi 7 MLO 设备前 5 字节前缀自动关联）与 `/sbin/pfctl -ss -v` 字节增量差分（自动跳过 NAT 镜像防双算），有人浏览总览页时每秒采样，闲置 15 秒自动休眠零占用。
3. **主备高可用（`ha/`）**
   - 支持 OPNsense（主）+ Docker 备机（备）Active-Standby 架构，配合 Kea DHCP RFC 5417 双 IP Option 138 实现无损切换与自动退让。

## 构建 Rust 引擎

```sh
cd vc100-opn-ui
cargo build --release --target x86_64-unknown-linux-musl
```

## 部署到 OPNsense

1. 从上游镜像 `joaoeraphaela624/vc100` 提取 `linux/amd64` 静态 `/ac` 二进制。
2. 将本仓库与编译好的 `/ac`、`vc100-opn-ui` 上传至 OPNsense 并执行：

```sh
sh scripts/install-opnsense.sh /path/to/ac /path/to/vc100-opn-ui
```

3. 登录 OPNsense WebGUI 进入「服务 → VC100 → 服务设置」，填写监听端口与管理员令牌，勾选启用并保存即可。
