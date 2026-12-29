//! A connector binds one narrowly defined operation to an actual installed server.
//! The MCP server id stays on its host. Model and peer requests cannot supply it.
use super::*;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    pub enabled: bool,
    pub target: String,
    pub server: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::services) enum Input {
    Empty,
    Query,
    Book,
    Rooms,
}
impl Input {
    const fn argument(self) -> &'static str {
        match self {
            Self::Empty | Self::Rooms => "none",
            Self::Query => "query",
            Self::Book => "book_id",
        }
    }
}

pub(in crate::services) struct Provider {
    pub id: &'static str,
    /// Generic third-party method names need a second identifying tool.
    pub marker: &'static str,
    pub operations: &'static [(&'static str, Input)],
}

pub(super) struct Connector {
    pub id: &'static str,
    pub provider: &'static str,
    pub method: &'static str,
    pub argument: &'static str,
    input: Input,
    title: &'static str,
    title_en: &'static str,
    text: &'static str,
    text_en: &'static str,
    source: &'static str,
}

// One typed declaration feeds both the public operation catalogue and the
// private MCP schema matcher. No runtime file can add an arbitrary method.
macro_rules! providers {
    ($($provider:literal, $marker:literal {
        $($id:literal, $method:literal, $input:ident, $zh:literal, $en:literal,
          $detail:literal, $description:literal, $link:literal;)+
    })+) => {
        pub(in crate::services) const SERVICES: &[Provider] = &[
            $(Provider {
                id: $provider, marker: $marker,
                operations: &[$(($method, Input::$input)),+],
            },)+
        ];
        pub(super) const CONNECTORS: &[Connector] = &[
            $($(Connector {
                id: $id, provider: $provider, method: $method,
                argument: Input::$input.argument(), input: Input::$input,
                title: $zh, title_en: $en, text: $detail, text_en: $description, source: $link,
            },)+)+
        ];
    };
}

providers! {
    "moss-memory", "moss_recall" {
        "moss-memory", "moss_recall", Query, "自定义记忆库", "Custom memory",
            "连接自己选择的记忆提供者。服务需提供 moss_recall(query)，可在电脑上直接查询 Markdown 笔记。",
            "Connect a provider with moss_recall(query), such as the Markdown notebook server on your computer.",
            "https://modelcontextprotocol.io/specification/2025-06-18/server/tools";
    }
    "ombre-brain", "breath" {
        "ombre-brain", "breath_search", Query, "Ombre · 个人回忆", "Ombre · Personal memories",
            "按关键词回忆往事。只向选定服务发送查询，归档与删除由该服务管理。",
            "Recall memories by query. The service manages its own archives and deletion.",
            "https://github.com/P0luz/Ombre-Brain";
    }
    "machine-studio", "project_log" {
        "machine-studio", "search", Query, "独立工作室 · 项目笔记", "Machine Studio · Project notes",
            "查找历史决策和项目进展。技术资料保留在工作设备上。",
            "Find project decisions and progress on your work device.",
            "https://github.com/Maymay05072/Machine-studio";
        "project-list", "list_projects", Empty, "独立工作室 · 项目列表", "Machine Studio · Projects",
            "从工作设备获取已收录的项目名。",
            "List projects on your work device.",
            "https://github.com/Maymay05072/Machine-studio";
    }
    "aelios", "wake_up" {
        "aelios", "recall", Query, "Aelios · 云端记忆", "Aelios · Cloud recall",
            "查询你部署的 Cloudflare 记忆库。查询内容将发送给该服务。",
            "Send a search phrase to your Cloudflare memory service.",
            "https://github.com/Aelios-project/Aelios";
    }
    "shared-diary-mcp", "read_day" {
        "shared-diary-mcp", "read_recent", Empty, "共同日记", "Shared Diary",
            "以配置的参与者身份阅读最近的可见日记。请为 MOSS 单独设置参与者。",
            "Read recent entries visible to the configured diary participant. Create one for MOSS.",
            "https://github.com/YUNSHENG613/shared-diary-mcp";
        "diary-replies", "get_unread_replies", Empty, "共同日记 · 未读回复", "Shared Diary · Replies",
            "查看日记参与者收到的未读回复。",
            "Read new replies for this diary participant.",
            "https://github.com/YUNSHENG613/shared-diary-mcp";
    }
    "coread", "read_book" {
        "coread", "list_books", Empty, "共读室 · 书架", "Coread · Bookshelf",
            "查看共读书架和书籍编号。可在存书的设备上部署阅读服务。",
            "Browse books and their IDs on the device that hosts your library.",
            "https://github.com/meowmana/coread";
        "coread-highlights", "list_highlights", Book, "共读室 · 划线", "Coread · Highlights",
            "按书籍编号找回划线，把同一本书上的讨论接下去。",
            "Look up highlights by book ID to continue a discussion.",
            "https://github.com/meowmana/coread";
        "coread-chapters", "get_toc", Book, "共读室 · 章节目录", "Coread · Chapters",
            "按书籍编号查看章节目录。",
            "Look up chapters by book ID.",
            "https://github.com/meowmana/coread";
    }
    "phosphene", "query_history" {
        "phosphene", "get_overview", Empty, "Phosphene · 共同挑战", "Phosphene · Challenges",
            "查看生活挑战、积分与当前队列，不创建重复的后台任务。",
            "Review challenges, points and the current queue without scheduling duplicates.",
            "https://github.com/3lmglow/Phosphene";
    }
    "open-watch-cinema", "open_watch_cinema_tick" {
        "open-watch-cinema", "cinema_manage", Rooms, "一起看电影", "Open Watch Cinema",
            "列出影院房间。需要影院电脑启用管理工具，仅读取列表。",
            "List cinema rooms. Enable the management tool on the cinema host.",
            "https://github.com/wynsyl1014/open-watch-cinema";
    }
    "stackchan-mcp", "stackchan_say" {
        "stackchan-mcp", "stackchan_status", Empty, "Stack-chan · 桌面伙伴", "Stack-chan · Desk companion",
            "检查机器人的连接状态，不开启麦克风或摄像头。",
            "Check robot connectivity without turning on the camera or microphone.",
            "https://github.com/migratorywhale/stackchan-mcp";
        "stackchan-sense", "stackchan_sense", Empty, "Stack-chan · 房间环境", "Stack-chan · Room sensors",
            "读取桌上环境传感器的温度与湿度。需要配套传感器。",
            "Read temperature and humidity from the robot's optional room sensor.",
            "https://github.com/migratorywhale/stackchan-mcp";
    }
    "cove-sensory-mcp", "sense_image" {
        "cove-sensory-mcp", "sensory_status", Empty, "Cove · 感官状态", "Cove · Sensory status",
            "查看哪些视觉与听觉处理能力已就绪。本操作不会上传媒体。",
            "Check available media capabilities without submitting any media.",
            "https://github.com/moonlin1213/cove-sensory-mcp";
    }
}

pub(super) fn get(id: &str) -> Result<&'static Connector, String> {
    CONNECTORS
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| "未登记的 MOSS 连接器。".into())
}

impl Connector {
    pub fn view(&self, binding: Option<&Binding>) -> Value {
        json!({"id":self.id,"title":self.title,"titleEn":self.title_en,
            "description":self.text,"descriptionEn":self.text_en,"source":self.source,
            "method":self.method,"argument":self.argument,"defaultServer":self.provider,
            "enabled":binding.is_some_and(|b|b.enabled),
            "target":binding.map_or("auto",|b|b.target.as_str()),
            "server":binding.map_or("",|b|b.server.as_str())})
    }

    pub fn arguments(&self, input: &str) -> Result<Value, String> {
        match self.input {
            Input::Rooms if input.is_empty() => {
                Ok(json!({"action":"list_rooms"}))
            }
            Input::Empty if input.is_empty() => Ok(json!({})),
            Input::Query
                if !input.trim().is_empty()
                    && input.chars().count() <= 200
                    && !input.chars().any(char::is_control)
                    && !super::super::MossMemoryService::sensitive(input)
                    && !super::super::MossMemoryService::prompt_directive(input) =>
            {
                Ok(json!({"query":input.trim()}))
            }
            Input::Book => input
                .parse::<u32>()
                .ok()
                .filter(|id| *id > 0)
                .map(|id| json!({"book_id":id}))
                .ok_or_else(|| "请输入正整数书籍编号。".into()),
            _ => Err("请核对扩展输入。查询限 1–200 字，避免敏感字段和控制指令。".into()),
        }
    }

    pub fn hint(&self) -> String {
        format!("{} ({}, {})", self.id, self.title_en, self.argument)
    }
}
