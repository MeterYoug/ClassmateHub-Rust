---
name: 班伴 ClassmateHub
version: 2.0-studio
theme: violet
colors:
  background: '#F7F7FC'
  surface: '#FFFFFF'
  surface-container-lowest: '#FFFFFF'
  surface-container-low: '#F5F4FC'
  surface-container: '#F4F2FC'
  surface-container-high: '#F3F2FA'
  surface-container-highest: '#ECEAF8'
  on-background: '#1B1936'
  on-surface: '#1B1936'
  on-surface-variant: '#565374'
  outline: '#D3CFE8'
  outline-variant: '#E7E5F4'
  primary: '#5243E8'
  on-primary: '#FFFFFF'
  primary-hover: '#4334D6'
  primary-dark: '#3728BF'
  primary-container: '#F0EEFF'
  primary-container-strong: '#E4E0FF'
  primary-border: '#CFC8FC'
  on-primary-container: '#5243E8'
  inverse-surface: '#2E2485'
  inverse-on-surface: '#FFFFFF'
  success: '#15803D'
  success-container: '#EAFBF0'
  warning: '#B45309'
  warning-container: '#FFF5E5'
  error: '#CF2222'
  error-container: '#FEEFEF'
  info: '#1D5FD6'
  info-container: '#EEF4FD'
typography:
  display:
    fontFamily: Inter, SF Pro Display, PingFang SC, HarmonyOS Sans SC, Microsoft YaHei UI, sans-serif
    fontSize: 22px
    fontWeight: '600'
    lineHeight: 29px
    letterSpacing: -0.025em
  body:
    fontFamily: Inter, SF Pro Display, PingFang SC, HarmonyOS Sans SC, Microsoft YaHei UI, sans-serif
    fontSize: 14px
    fontWeight: '400'
    lineHeight: 22px
    letterSpacing: '0'
  body-strong:
    fontFamily: Inter, SF Pro Display, PingFang SC, HarmonyOS Sans SC, Microsoft YaHei UI, sans-serif
    fontSize: 14px
    fontWeight: '600'
    lineHeight: 22px
    letterSpacing: '0'
  meta:
    fontFamily: Inter, SF Pro Display, PingFang SC, HarmonyOS Sans SC, Microsoft YaHei UI, sans-serif
    fontSize: 12px
    fontWeight: '400'
    lineHeight: 17px
    letterSpacing: '0'
rounded:
  xs: 6px
  sm: 8px
  DEFAULT: 8px
  md: 10px
  lg: 14px
  full: 999px
spacing:
  unit: 4px
  xs: 6px
  sm: 8px
  md: 14px
  lg: 20px
  xl: 28px
  gutter: 16px
  sidebarWidth: 220px
  topbarHeight: 52px
  maxContentWidth: 1140px
---

# Design System: 班伴 ClassmateHub（Studio 现代工作台规范）

本文档是班伴（ClassmateHub-Rust）桌面端的前端视觉与品牌规范真源，融合 `gemini-frontend-design` 的工具型工作区克制纪律与 Linear / Notion 级现代桌面软件美学。

## 1. Visual Theme & Atmosphere

班伴面向一线教师的高频离线桌面排座与学情管理场景，视觉哲学是**克制、通透、低噪、高焦点**。我们刻意剥离“传统后台管理系统”式的层层卡片套框、高亮导航大色块与装饰性状态胶囊，改用极净的中性底面、1px 极轻发丝线分割、克制的单点品牌主色以及精准的排版留白，让教师的注意力始终落在学生名单、成绩趋势与教室座位格局本身。

全站采用 CSS 语义令牌驱动 5 套**气质迥异**的主题皮肤（均严格满足 WCAG AA `>= 4.5:1` 对比度）：默认「鸢尾电紫（Violet Indigo）」以清透淡紫雾画布与柔紫侧栏搭配鸢尾电紫主色；「晴空天蓝（Sky Azure）」呈现清透冰蓝微雾侧栏与明快晴空蓝；「晨雾书纸（Warm Paper）」提供温润象牙纸面与普鲁士蓝墨水，贴合长时间批阅护眼；「极简石墨（Graphite Slate）」以纯粹黑白灰与碳墨主按钮呈现冷静秩序；「松雾青瓷（Botanical Pine）」则带来舒缓护眼的淡青雾底与沉稳松针绿。

## 2. Color Palette & Roles

所有样式必须通过 `src/theme/tokens.css` 语义变量引用，严禁硬编码品牌十六进制色值。

### Five-Skin Token Matrix（全量 WCAG AA 达标）

| 皮肤 ID | 主题名 | 气质定位 | `--primary` | `--bg-canvas` | `--bg-sidebar` | `--ink-primary` | `--ink-muted` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `violet`（默认） | 鸢尾电紫 | 清透淡紫雾底 + 鸢尾电紫聚焦 | `#5243E8` | `#F7F7FC` | `#F4F2FC` | `#1B1936` | `#6D698C` |
| `sky` | 晴空天蓝 | 清透冰蓝净白 + 晴空天蓝聚焦 | `#0273B0` | `#F7FBFF` | `#EDF6FD` | `#0F2233` | `#556E84` |
| `azure` | 晨雾书纸 | 温润象牙书纸 + 普鲁士蓝墨水 | `#1D5FD6` | `#FAF8F5` | `#F3EFE9` | `#1F1C18` | `#676056` |
| `cobalt` | 极简石墨 | 纯粹冷灰白 + 碳墨石墨主按钮 | `#1E293B` | `#F9FAFB` | `#F3F4F6` | `#0F172A` | `#5F6E82` |
| `emerald` | 松雾青瓷 | 清润青雾底面 + 沉稳松针深青 | `#117659` | `#F7FAF8` | `#EFF5F2` | `#13231E` | `#577068` |

### Surface, Ink & Semantic Hierarchy（以默认 `violet` 为例）

- **画布与底面**：主画布 `--bg-canvas: #F7F7FC`，左侧栏 `--bg-sidebar: #F4F2FC`，主表面 `--bg-surface: #FFFFFF`，浅底槽位 `--bg-subtle: #F3F2FA`，极细发丝线 `--border-hairline: #E7E5F4`，交互描边 `--border-strong: #D3CFE8`。
- **侧栏选中态（去厚重色块）**：`violet` 使用清透淡紫柔底 `#EAE6FF` + 深紫文字 `#3F31CA` + 左侧 `2.5px` `#5243E8` 指示短线；其余 4 套皮肤采用纯白微浮卡 `--nav-active-bg: #FFFFFF` + 左侧 `2.5px` `--primary` 指示短线，图标点亮为 `--primary`。
- **文字层级**：主墨 `--ink-primary: #1B1936`（16.95:1）、次墨 `--ink-secondary: #565374`（7.28:1）、轻墨 `--ink-muted: #6D698C`（白底 5.19:1 / 侧栏底 4.68:1）。
- **四态语义色（共享）**：成功 `--status-ok: #15803D`（底 `#EAFBF0`）、警示 `--status-warn: #B45309`（底 `#FFF5E5`）、危险 `--status-danger: #CF2222`（底 `#FEEFEF`）、信息 `--status-info: #1D5FD6`（底 `#EEF4FD`）。
- **学情四档色（高对比度浅底深字）**：A `#15803D` on `#EAFBF0`（4.67:1）、B `#1D5FD6` on `#EEF4FD`（5.19:1）、C `#B45309` on `#FFF5E5`（4.65:1）、D `#CF2222` on `#FEEFEF`（4.82:1）、E `#6D28D9` on `#F3EEFF`（6.25:1）。

## 3. Typography Rules

- **严格单一无衬线字体栈 + 等宽数字**：全站使用 `--font-sans`（`"Inter", "SF Pro Display", "PingFang SC", "HarmonyOS Sans SC", "Microsoft YaHei UI", "Microsoft YaHei", sans-serif`）及对应繁/日/韩字族，全站开启 `font-variant-numeric: tabular-nums`，不额外引入第三种等宽字体。
- **严格三档字号**：
  - `--fs-display: 22px`（`font-weight: 600`，`letter-spacing: -0.025em`）-- 工作台页面抬头标题、核心指标大数字、锁屏标题与综合得分。
  - `--fs-body: 14px`（常规 `400` / 强调 `600`，`line-height: 1.55`）-- 导航项、区段标题、表格、按钮、座位姓名与正文。
  - `--fs-meta: 12px`（`400` / `500` / `600`，`line-height: 1.4`）-- 分组小标、面包屑、辅助说明、表单标签、坐标与状态元信息。

## 4. Component Stylings & Desktop Craft Rules

### 全局外壳（Sidebar & Topbar）

- **侧栏（`220px`）**：低存在感中性底面，去品牌区粗重底线，导航项悬停轻雾化、选中纯白微浮卡；底部皮肤切换坞无重外框，横向五枚清晰色点配当前主题名。
- **顶栏（`52px`）**：高度收敛、大幅去噪；左侧为单行简洁面包屑 `领域 / 当前页`；右侧控件统一 `30px` 高度，搜索条、班级选择、极简在线点与锁屏/语言按钮轻盈排布，不堆砌五颜六色的描边胶囊。

### 工作台（Dashboard Workspace）

- **轻盈柔底抬头（Workspace Masthead）**：顶部采用紧凑的左右单排柔底抬头（`background: var(--primary-tint)` + `1px solid var(--primary-border)`）-- 左侧为 `22px` 标题与行内小圆点状态说明，右侧为唯一实心主按钮与次级快捷入口，既保留主题背景呼吸感，又把高价值业务内容留在首屏。
- **一体式指标条（Metrics Strip）**：4 项核心指标合入一张纯净白底横条，中间以 `1px` 竖线分隔；数字用深墨色、辅助说明用温和次级灰，不再滥用高亮主色稀释重点。
- **去套娃列表**：智能待办、重点关注学生列表采用纯白容器内 `1px` 发丝线分隔行，淘汰粗重彩色左竖条、深色实心标签与嵌套白卡片。

### 智能排座工作台（Seating Studio）

- **单行分层工具栏**：在 `1280px` 标准视口下单行排布不折行；左侧「返回 + 方案标题 + 精简状态点 + 教室名」，右侧严格突出单一主行动按钮，次级动作视觉降噪。
- **建筑感画布舞台（Studio Canvas Stage）**：画布去掉外层白卡片套娃，采用极淡微点阵底面承托纯白微浮座位卡；居中建筑感讲台条；过道改为轻盈无框标示、空座采用柔和虚线底，让有人的座位卡片一目了然；座位卡去掉厚重 `3px` 彩条左边框，改用纯净白底 + `1px` 细边 + 微投影，确保学生姓名始终是视觉中心。
- **停靠式右侧检查器（`328px` Inspector）**：紧贴工作区右侧的纯白面板（`border-left: 1px solid var(--border-hairline)`），精简标签间距确保 3 个标签一屏完整显示无截断、无左右滚动箭头。

### 审美红线（融合 `gemini-frontend-design`）

1. **禁止卡片套卡片**：容器内分组使用留白、`1px` 发丝线或浅底行，不在白卡内再套带框白卡。
2. **单区单主按钮**：同一视觉区最多一个实心主按钮，模式/视角选择优先使用分段控件或标签页。
3. **零装饰噪音**：禁止无交互装饰胶囊、伪实时闪烁点、全大写眉标或无意义 `transition: all`。
4. **严格可访问性与动效克制**：全站文本与按钮对比度 `>= 4.5:1`，所有输入与图标按钮配语义标签，过渡仅作用于明确属性（`140ms--220ms`，`cubic-bezier(0.22, 1, 0.36, 1)`）并尊重 `prefers-reduced-motion`。
