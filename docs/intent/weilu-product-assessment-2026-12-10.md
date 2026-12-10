# 围炉产品评估：优缺点与竞品侦察（2026-12-10）

> 状态：**已落档**（2026-12-10 用户「落档」确认）。本文是产品评估，不是准入裁决，不改动在制的 `SPEC-ui-enrich` 线。
> 方法：三路并行侦察（全球消费级个人 agent / 本地优先 AI 桌面与 PKM / 中国市场）+ 内线证据（`SPEC.md`、发布前总检、T20 验收清单、意图卷、真机试点记录）。
> 口径：以十四叔本人「每天自用」的尺子为主；商业/发布向短板单列 B 层，自用可先不计分。
> 可信度：本轮 WebFetch 对 github.com 与多数官网被网络策略拦截，竞品数字多为第三方快照，按量级看；「未证实」项见文末清单。

## 一句话结论

**严格同类没有，但两侧夹击已经成型。** 围炉是公开市场唯一把「跨源生活语料 → 本机脱敏 → 陪谈/台账 → 周期复盘 → 写回」整条链握在手里的产品；可它的每一个单点（本地、BYOK、记忆、写回、定时任务、甚至复盘仪式）都已被免费开源或大厂免费产品覆盖。**差异只在整条链，而整条链上目前断了两处关节：决策→结果回填（G16）、日常记忆不生长。** 这两处不补，「懂你」就停在第一次导入。

---

## 一、侦察结果：到底有没有同类

### 1.1 命中矩阵

判定列：①跨源生活语料导入 ②周/月/年复盘 ③本地+BYOK/本地模型 ④Windows 桌面 ⑤写回笔记。

| 产品 | ① | ② | ③ | ④ | ⑤ | 接近度 |
|---|---|---|---|---|---|---|
| **围炉** | ✔ | ✔ | ✔ | ✔ | ✔ | **5/5** |
| Life OS Assistant / FLOWnote（Obsidian 插件） | ✘ 仅 vault | ✔ | ✔ | ✔ | ✔ | 4/5 宽口径 |
| Rowboat（YC S24，16.6k★） | ◐ 工作邮件/会议/历史对话 | ◐ 定时 agent | ✔ | ✔ | ✔ | 3.5 |
| ChainlessChain 无链之链 | ✔ 微信/QQ/淘宝/京东/支付宝 | ◐ 5 个分析技能 | ✔ | ✔ | ✘ | 3.5 |
| Pieces | ◐ 只向前采集、不导历史 | ✔ 日/周摘要 | ✔ | ✔ | ◐ MCP 输出 | 3.5 |
| OpenHuman（42.6k★，上线约 4 个月） | ◐ 118 个 SaaS OAuth | ✘ | ✔ | ✔ | ◐ 本地 Markdown | 3 |
| Khoj | ◐ 文档 | ✘ | ✔ | ✔ | ◐ 只读问答 | 3 |
| AnythingLLM / Cherry Studio | ◐ 文档 | ✘ | ✔ | ✔ | ✘ | 3 |
| TraceMemo 迹忆 / wechat-ai-memory | ◐ 仅微信 | ✘ | ✔ | ✔ | ◐ 导出 | 3 |
| MineContext（字节开源） | ◐ 屏幕感知 | ✔ 日/周 | ✔ | ? Win 未证实 | ✘ | 2.5–3 |
| Goose（26k★，MCP 生态） | ✘ | ✘ | ✔ | ✔ | ◐ 文件系统 | 2.5 |
| Claude Cowork | ◐ 授权本地文件夹 | ◐ 定时任务 | ✘ 云默认 | ✔ Win beta | ◐ | 2.5 |

**严格四/五条全中的直接同类：三路侦察一致——没有。**
宽口径下有两个 Obsidian 插件（Life OS Assistant、FLOWnote）四条全中：只吃笔记单源、免费、本地 Ollama、日/周/月/年复盘 + 原生写回。**这是本轮最重要的一条坏消息：被当作护城河的「仪式 + 写回」，已经是免费天花板。**

### 1.2 五个最该盯的威胁（按威胁度）

1. **ChainlessChain 无链之链**——数据管道最像：微信/QQ/淘宝/京东/支付宝/9 家 AI 聊天，本地 SQLCipher，本地 LLM（Ollama 默认）。差的是仪式与写回。**微信源是围炉拿不到的**；它加一个「周报技能」就能吃掉围炉一半差异。可信度备注：用户数/融资全自报，融资栏是占位符，工程可信度未证实——方向危险，数字打折。
2. **Rowboat / OpenHuman 集群**——本地 Markdown 脑 + 写回 + 自选模型 + Windows + 定时 agent，免费开源、星数暴涨。只差「中国消费语料 + 复盘仪式」。
3. **Life OS Assistant / FLOWnote**——证明「复盘 + 写回」是免费功能，不是卖点。
4. **Claude Cowork / Apple Siri / Microsoft Recall（Pantheon）**——平台级：把「记得你」变成系统默认，$20/月或随机器免费。
5. **品类死亡名单**：Heyday（收购关停）、Dot（关停）、Rewind/Limitless（Meta 收购→永久关停）、Mem.ai（2026-11 宣布停服）、Personal.ai（转 B 端）。**2024–2026 独立个人记忆产品几乎全灭，活下来的全是「记忆之上的具体工作流」。** 对围炉的定位判词：**别做第二大脑，做复盘教练。**

### 1.3 最接近的三个，逐条比

**Rowboat（结构最像，场景最不像）**
- 像：本地 Markdown「脑」、反向链接知识图谱、写回、自选模型（含 Ollama/LM Studio/任意 OpenAI 兼容）、Windows、定时后台 agent。
- 不像：数据源是工作邮件/会议/Slack，不是消费生活语料；无「周/月/年复盘仪式」；无进模型前的独立脱敏闸；无中文语料入口。
- 威胁：它若加「个人生活语料 + 仪式」，围炉的结构差异被吃掉一半。

**ChainlessChain（数据管道最像，仪式最不像）**
- 像：中国消费级语料覆盖比围炉还狠（微信/QQ/淘宝/京东/支付宝/AI 聊天），本地 SQLCipher，本地模型。
- 不像：只有 5 个一次性分析技能（消费/出行/通信/偏好/时间），无周/月/年仪式、无写回；可信度未证实；依赖非官方导出/解密，平台一变就断。
- 威胁：最大。它补仪式比围炉补微信容易。

**Life OS Assistant / FLOWnote（仪式 + 写回免费）**
- 像：日/周/月/年复盘、写回 Markdown、可跑本地 Ollama、在 Windows 的 Obsidian 里运行。
- 不像：只吃 vault 单源；插件而非独立应用；无脱敏管线、无 agent loop、无自动更新。
- 威胁：把「仪式 + 写回」变成免费能力，围炉不能只卖这一半。

**旁证**：OpenHuman/Goose 证明「本地记忆 + 执行」免费且生态强；Pieces 证明「日/周摘要」可产品化但只向前采集；MineContext 证明「本地 + 周期总结」已被开源做到；大厂 ima/豆包/元宝/Kimi 免费覆盖「记录 + 问答 + 通用记忆」，但不碰跨源生活语料与仪式。

---

## 二、按自用尺：长板

1. **整条链唯一。** 侦察三路没有第二个 5/5。竞争者在做「往里丢文档问问题」，围炉在做「先懂你从哪来」。
2. **脏活已经跑通，不是纸面。** 结绳阶段实打实导入过京东 14 年 1864 单、元宝 842 会话、Obsidian 1382 文本；产品里 H1–H8 真机试点全过（扫码、增量、对账、失效演练）。这类入口没有开源项目愿意碰。
3. **脱敏是独立工序，不是事后过滤。** 五类 PII 在交给模型前打码，mock 全链审计零命中。全球竞品的 PII 处理大多只针对屏幕（Screenpipe），没有一个把「进模型前的独立脱敏闸」做成产品架构。
4. **决策台账是复利资产。** 五段结构（背景/选项/否决理由/拍板/结果）+ 同意门 + 只增不改白名单——把「拍完就忘」变成可回溯的第一份结构化个人史。
5. **写回 Obsidian 有粘性。** 产物落在用户自己的 vault，迁移恐惧低，中文 Obsidian 社区是天然口碑场。
6. **单人自用的工程红利。** BYOK 零边际成本、无云端运维、无获客压力；danqing 引擎在手，交互可自己捏到别人捏不到的细度（聊天 UI 八批验收是证据）。
7. **可演化缝已立。** `PlatformAdapter` / `WritebackTarget` / 语料来源插件化——加一个源 = 一个模块 + 一处注册。这是长期对抗「多源运维债」的正确形状。

---

## 三、短板

### 3.1 A 层：自用会硌手（每天都能撞到）

1. **决策→结果闭环是断的。** 台账五段有「结果」，但只在入账时能写、事后无回填入口（G16，`danqing-weilu/docs/release-audit-2026-12-09.md:125`）。复盘缺「假设是否兑现」的数据源——台账会滑向死账本。**这是「懂你」的命门：agent 永远不知道自己的建议后来对不对。**
2. **记忆是快照，不是生长。** 语料导入一次即静态；日常聊天、入账、修正都不反哺画像；离开桌面没有捕获手段（无移动端、无语音、无随手记）。个人 agent 的记忆应越用越厚，围炉的越用越旧。
3. **检索浅。** FTS5 + 中文分词，无 embedding（`danqing-weilu/SPEC.md:230`）。「去年双十一到底买了什么、当时为什么犹豫」这类跨时间语义查询会打折——而这正是「懂你」最该赢的场景。
4. **零主动性。** 只被动问答。不会在没问时说「上周那个决定该回看结果了」，不会在同类消费出现时提醒「你上个月否决过」。陪伴感大半来自主动，目前没有。
5. **发布闸没真正开过。** T20 的 A–F 共 14 项全空（`danqing-weilu/tasks/acceptance-pending.md:7`），真 key 全链、真同步、更新下载安装、干净机器未验——机器测试绿 ≠ 产品成立。
6. **余 24 条可延缺陷里，多条高频硌手**：回答截断无检测（G12）、模型失败标成「已停止」（G14）、工具旁白在落定瞬间消失（G15）、导入与同步并发丢账（G18）、跨页错误无声（G20）、settings 静默吞错（G21）、台账无检索（U15）、同名议题不可辨（U7）、删除无撤销（U8）、保存语义混杂（U10）。出处同 `danqing-weilu/docs/release-audit-2026-12-09.md`。
7. **冷启动陡。** 空语料 = 零价值；第一小时要按图文手动导出。留存死在这一小时。
8. **加密口径是半句承诺。** 语料仍是脱敏明文、FTS 索引明文（Q4，`danqing-weilu/SPEC.md:249`）；静态加密列 v1.x。「数据不出门」的强度完全押在脱敏零漏检上。
9. **单机单平台。** Windows-only、无同步、无移动端；换机等于重来（数据能搬，体验断）。

### 3.2 B 层：发布才会痛（结构/商业，自用可先不计分）

10. **单点全部商品化。** 本地、BYOK、本地模型、写回、定时任务、记忆——2026 年没有一项还是差异点。OpenHuman 4 个月 42.6k★、Rowboat 16.6k★、Cowork $20/月、Siri/Recall 随系统免费。
11. **数据管道两头受制。** 最高信号的微信/QQ 正文拿不到；京东/元宝导出非官方路径、平台一改就断、合规灰区。每个源都是长期债，单人带宽是硬上限。
12. **BYOK 墙 + 大厂免费替代。** 目标人群窄到「有 key、会导出、要复盘、且不信任云端」；豆包 4.19 亿 MAU 免费。
13. **付费心智是百元级。** ChatWise $29 买断、Cherry 免费、flomo ¥99–299/年；国内 To C 获客贵（Get笔记 5 万 DAU 仅 1.66 万付费）。隐私是门票不是溢价——「告知本地加密后愿付高价」19%→47% 只是小样本，且 55% 的人明确拒绝让 AI 接入邮箱/日历/银行。
14. **两侧合围成本极低。** ChainlessChain 加周报、Life OS 加微信/订单 adapter，都能逼近围炉。窗口在收窄，不是静态空位。

> 定位备注（不翻案，只定位）：`SPEC-ui-enrich` 提升的是「像不像 2026 年的应用」，**不改变上面任何一条结构短板**。它值得做，但别把它当「懂不懂你」的解药。

---

## 四、想象力评估：如果它真是十年的个人 agent

用四个画面当测试，缺口会自己浮出来：

- **画面 1**：三个月后问「上次装修报价我到底怎么决定的？」→ 台账五段能答，**「后来结果怎样」答不了**。缺结果回填（G16）。
- **画面 2**：买了个东西，第二天围炉主动说「这笔和你上个月否决的那单是同类，当时你否决的理由是 X」→ **现在不会发生**。缺主动 + 实时订单入口。
- **画面 3**：在外面想到一个决定，手机记一句，晚上回家它已在议题里等着 → **做不到**。缺移动/随手捕获。
- **画面 4**：年度复盘时它指出「你有 3 次在同一类决定上反悔」→ 需要**结果字段 + 跨期语义检索**；现在结果字段是空的。

四个画面指向同一句话：**围炉已经有闭环的骨架，但缺两个关节——「结果回填」让复盘变成学习，「持续捕获」让记忆生长。** 补上这两处，它才是「陪练」；补不上，它就是「一个很懂导入的聊天壳」，而这恰好是竞品免费覆盖的那一层。

---

## 五、下一轮候选：只补三件（供裁，不构成承诺）

1. **结果回填（G16）**——台账详情加「补结果」，复盘引用结果字段。最小改动，把复盘从总结变成学习闭环。S/M。
2. **记忆生长**——日常入账/聊天产出的新事实能进画像或语料（哪怕先做手动「记一笔」），下次陪谈能引用。M。
3. **主动回看**——本机通知/状态行：「这周有 2 条决策到回看期」「上次同类决定的结果是 X」。不做全自动抓屏、不做后台常驻录入。S/M。

**明确不做**（防跑偏）：模型接入广度竞赛、MCP 生态、屏幕录制/全天候采集、第二大脑存储赛道、移动端优先。围炉的窄而深，是它唯一活得下来的理由。

---

## 六、与既有失效标志对照（`danqing/docs/intent/personal-agent-2026-12-03.md` §七）

| 编号 | 标志 | 2026-12-10 状态 |
|---|---|---|
| FM-1 | 京东/元宝导出通道被封禁或改版 | 风险仍在：导出/解密均为非官方路径，平台一改就断；v1.0 手动导入隔离了一部分 |
| FM-2 | 系统吸收（Recall/Copilot、豆包/元宝/WorkBuddy） | **部分兑现**：Recall/Pantheon、Siri、Cowork 把「记得你」变系统默认；大厂免费覆盖记录+问答+通用记忆；但未覆盖「跨源生活语料 + 仪式」 |
| FM-3 | 开源截胡（加入中文历史语料导入） | **两侧逼近、未完全兑现**：OpenHuman/Rowboat 未接中文生活语料；ChainlessChain 接了但无仪式；Life OS/FLOWnote 有仪式但单源 |
| FM-4 | BYOK key 墙 | 未变；目标人群仍窄 |
| FM-5 | 合规：平台 ToS / PIPL | 未变；自动拉取移 v1.1 后风险下降，导出非官方仍灰 |
| FM-6 | 关②无人付费 | 未验证；品类死亡名单（Heyday/Dot/Limitless/Mem/Personal.ai）给出谨慎信号 |

---

## 七、来源与可信度

### 7.1 主要来源（按侦察路）

- 全球消费级：OpenHuman（github.com/tinyhumansai/openhuman）、Rowboat（ycombinator.com/launches/Rma-rowboat-your-ai-coworker-with-memory、github.com/rowboatlabs/rowboat）、Sentient OS（YC F26）、Pieces（pieces.app、docs.pieces.app）、Khoj（github.com/khoj-ai/khoj）、Kind（itbrief.co.nz）、Underdog（36kr）、Screenpipe（screenpipe.com、github.com/screenpipe/screenpipe）、TwinMind、Omi（omi.me）、Microsoft Recall（learn.microsoft.com）、Claude Cowork（claude.com/product/cowork）、Apple Siri（thenextweb.com）。
- 本地优先与 PKM：AnythingLLM（docs.useanything.com）、Goose（morphllm.com 对比、github 第三方快照）、Cherry Studio（github.com/cherryhq/cherry-studio）、Obsidian Copilot（github.com/logancyang/obsidian-copilot）、Smart Connections、Logseq、Msty、Jan、LM Studio、Chatbox、BoltAI、Open WebUI、Mem0/Letta（vectorize.io）、Recall（getrecall.ai）、Rosebud（rosebud.app）、MineContext（CSDN 介绍）、Rewind/Limitless（remyndai.com）。
- 中国市场：ChainlessChain（chainlesschain.com、docs.chainlesschain.com、github.com/chainlesschain/chainlesschain）、QwenPaw（github.com/agentscope-ai/QwenPaw）、TraceMemo（github.com/Wxw-Gu/TraceMemo）、wechat-ai-memory（github.com/ikevss/wechat-ai-memory）、Life OS Assistant（github.com/Xiaoqiang-Huang/obsidian-life-os-community）、FLOWnote（obsidianstats.com）、超级小爱 PC（zol.com.cn、itbear.com.cn）、ima/豆包/元宝/Kimi（QuestMobile、Sensor Tower 等第三方）、flomo（help.flomoapp.com）、Get笔记（小红书、c114）、ChatWise（chatwise.app）、Skywork（pingwest.com）、MiniMax Agent（iheima.com）。
- 市场与付费信号：IDC 中国智能终端洞察（ithome）、尚普本地加密调研（survey.shangpu-china.com）、南都 OpenClaw 问卷（163.com）、极客公园端侧 AI 付费圆桌（geekpark.net）、久痕 remio 商业化复盘（huxiu.com、c114.net.cn）、360doc 关停（infoq.cn）。

### 7.2 未证实清单

- OpenHuman / Sentient OS / Kind 的复盘能力与定价细节；OpenHuman 星数为第三方快照。
- Screenpipe 是否支持 BYOK；Kind 的 Windows 支持；MineContext 的 Windows 支持。
- ChainlessChain 的用户数、融资（融资栏为占位符）、npm 下载量为自报。
- 各家真实用户数多为第三方聚合或厂商自述，按量级看。
- 「告知本地加密后愿付高价 19%→47%」为小样本单品类调研，需打折看。

### 7.3 维护约定

- 品类竞速在 2026 年，建议**每季度扫一次**；任何竞品宣布「中文消费语料导入」或「周/月/年复盘」即回看本文。
- 若围炉恢复发布口径，`FM-2` / `FM-3` 需按本文更新判定，不再写「未兑现」。

---

*本文只到诊断与候选，不裁下一轮；`SPEC-ui-enrich` 在制线不因此改动。*
