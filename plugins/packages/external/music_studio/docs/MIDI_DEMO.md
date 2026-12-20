# 内置 MIDI 示范

音乐工作台现在位于 `plugins/packages/external/music_studio`。插件 ID `com.operit.music_studio`、公开 API 路径 `src/api.ts` 和持久工程格式保持不变。

## 来源与内容

用户于 2026-11-17 本地提供以下两份文件。这里记录文件名与 SHA-256 用于验证来源；不推断编配者或授权范围。

| 模板 ID | 原文件名 | SHA-256 |
| --- | --- | --- |
| `the-world-revolving` | `THE_WORLD_REVOLVING_[Jevil's_Battle_Theme]_-_DELTARUNE.mid` | `b367d0aefa0e3db28bff208e6ccc41fe5d775d3ffc7b327c1775b5a9485626b6` |
| `field-of-hopes-and-dreams` | `The_Field_of_Hopes_and_Dreams_(Deltarune).mid` | 4dfc69b6d3c17d453205dfa54252bff44cdffe5d671bf92c2d4329ce6a492ed3 |

第一首 19 条音符轨、11,410 个音符、160 小节，2/4，精确速度 `60000000 / 631580` BPM，202.1056 秒。第二首 17 条原始轨中 16 条含音符、5,275 个音符、168 小节，2/4，精确速度 `60000000 / 480001` BPM；源 MIDI 161.268335975 秒，工程补齐最后不足一小节的空白。

原先那份仅含 POWER 鼓轨的文件不再打包。四首旧内置曲目也已移除；已经保存到用户数据库的工程不因升级而被删除或覆盖。

## Operit 2 · Coda 与巴赫

| 模板 ID | MIDI 文件 | SHA-256 |
| --- | --- | --- |
| `operit-coda` | operit-coda.mid | `421a4663e8191c2aa74a26f42e1294917b20176adffcedf56e0d6b9b0495babb` |
| `bach-prelude` | bach-prelude.mid | `874e07d0479542971bfceaf420d6117da8d602d89d26eea4610e7dd1ef58bf26` |

宣传片使用纯配乐版 `Operit2-Coda.flp`（SHA-256 `b9d3793f5dd353fe1b4bee29556dac6ffc5234048bdfbe8bbecdfc7442212464`）。按播放列表展开 54 个片段，保留 96 PPQ、120 BPM、钢琴双手和四组弦乐。省略音源专用弓法切换键，将弦乐 CC1 曲线按 0.01 的最大线性插值误差简化后量化成 MIDI CC11，导入为工作台音量自动化。大鼓、通鼓和小鼓按 GM 鼓键重新分配。798 个演奏音符共 9 轨，原片 89 秒，工程补齐为 45 小节。原工程的 Kontakt 音色、混音插件和成片动作音效均未打包。

从 0.1.6 起，新建 Coda 工程的前六轨使用宣传片早期工程 `Operit2-Reprise/Keys` 的 01、02、04、05、06 和 `Operit2-Windowlight/Keys` 的 02 单音。两条钢琴声部分别以 A4、D3 为原音，四组弦乐分别以 E5、D4、A3、D2 为原音，保留各自独立的左右声道。鼓轨继续使用合成器。已有工程沿用保存时的音色设置。

0.1.7 新建 Coda 时，以 FL 工程分轨导出的 89 秒立体声音频为参照，按各轨相对电平和左右声道能量差校准采样与合成鼓。以大提琴为基准，钢琴左手、右手和小提琴分别低约 4.4、7.5 和 15.7 dB。均衡、声像和混响可逐轨编辑。音符和弦乐力度自动化保持不变。

巴赫《C 大调前奏曲》BWV 846 使用 [Mutopia Project 第 5 号作品](https://www.mutopiaproject.org/cgibin/piece-info.cgi?id=5) 的 [原始 MIDI](https://www.mutopiaproject.org/ftp/BachJS/BWV846/wtk1-prelude1/wtk1-prelude1.mid)，由 Tobias Erbsland 制谱，标注为 Public Domain。保留双手分轨、549 个音符、35 小节和 60 BPM，用毡槌钢琴演奏。

## 转换规则

- `npm run build:demo` 使用 `scripts/import-demo-midi.mjs` 读取四份 MIDI 文件，生成 `src/shared/templates/midi-data.ts`。构建不依赖网络或第三方 MIDI 库。
- 读取 PPQ、原始拍号、精确速度、Note On/Off、running status、MIDI 端口、Program Change、静态音量/声像以及 CC64 踏板。Note On 力度 0 按 Note Off 处理；重叠同音按先进先出配对。
- 保留所有音符的 MIDI 音高、起始 tick、力度和轨道归属。踏板延长转换为音符时值；第二首存在零时值事件，转换为最小 0.01 拍。数据源中的原始文件不修改。
- 保留含音符的原始轨，空轨不生成空的工作台声道。鼓通道映射模拟鼓组；旋律按 GM 类别映射钢琴、电钢、钟琴、木质拨弦、风琴、弦乐、铜管、主奏等合成音色。源文件没有轨名时使用乐器名。音色与混音是合成近似，不保证还原原音源。
- 每份文件使用固定速度，前两首为 2/4 拍，后两首为 4/4 拍；转换器会拒绝以后引入的变速或变拍示范，避免静默丢失时间信息。它是构建时示范转换工具，尚未向用户提供任意 MIDI 上传导入入口。
- 每 16 小节提供一个中性的 `MIDI · 小节范围` 导航块；不虚构 Intro、Drop 等曲式。
- 工程支持 256 小节、整工程 16,000 音符、单轨 6,000 音符；WAV 音乐部分上限 240 秒，追加 3.2 秒效果尾音。JSON 导入上限 8 MB，确保完整示范可以导出后再导入。

## 打击乐音色

鼓引擎按 GM 音高区分底鼓、军鼓、踩镲、六档通鼓、镲片、牛铃、邦戈与康加。第一首使用的 Crash 2（57）属于噪声镲片；第二首的邦戈（60/61）与康加（63/64）采用各自固定调音的短促膜振动。它们不再落入带明显音高下滑的通鼓备用音色。未支持的打击乐使用短噪声，避免凭空生成下坠音；底鼓和通鼓保留自身的短音高瞬态。

## 使用

首次安装默认打开第一首；顶部工程菜单的「新建示范工程」直接列出四首曲目；音色库的「工程模板」也可创建任一示范。AI 调用 `music_project.create` 时传相应模板 ID。不传 template 仍创建空白工程。打开旧工程的用户需主动创建新示范，升级不会替换当前创作。

构建打包会清理已删除源文件对应的旧 JS 输出，避免旧曲残留在安装包。原始 MIDI 随插件打包，可核对哈希。浏览器本地数据和宿主 PluginConfig 数据各自独立。

## 用户混音

2026-11-17 将用户本地保存的《The Field of Hopes and Dreams》混音纳入默认示范：各轨音量、萨克斯合成参数、效果器开关及参数由 `field-mix.ts` 保存，音符继续读取原始 MIDI。保留用户新增的空 Haas 低音轨，因此新工程共 17 轨、5,275 音符。试听独奏状态在示范中关闭，整首编配正常播放；用户原工程保持不变。新建示范会深拷贝参数，后续编辑不会污染其他新工程。
