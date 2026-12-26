use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use operit_model::ContextWindowBreakdown::ContextWindowBreakdown;
use operit_providers::chat::EnhancedAIService::EnhancedAIService;
use operit_store::PreferencesDataStore::{mutableStateFlow, MutableStateFlow, StateFlow};

type WindowSnapshot = (i64, Option<ContextWindowBreakdown>);
type WindowState = (i64, Option<WindowSnapshot>);

#[derive(Clone)]
pub struct TokenStatisticsDelegate {
    pub cumulativeInputTokens: i64,
    pub cumulativeOutputTokens: i64,
    pub currentWindowSize: i64,
    pub perRequestTokenCount: Option<(i64, i64)>,
    pub cumulativeInputTokensFlow: MutableStateFlow<i64>,
    pub cumulativeOutputTokensFlow: MutableStateFlow<i64>,
    pub currentWindowSizeFlow: MutableStateFlow<i64>,
    pub perRequestTokenCountFlow: MutableStateFlow<Option<(i64, i64)>>,
    pub lastCurrentWindowSize: i64,
    pub cumulativeInputTokensByChatKey: HashMap<String, i64>,
    pub cumulativeOutputTokensByChatKey: HashMap<String, i64>,
    // Sends and summaries run on deep-cloned workers; estimates must reach the owning Core.
    windows: Arc<Mutex<HashMap<String, MutableStateFlow<WindowState>>>>,
    pub perRequestTokenCountByChatKey: HashMap<String, Option<(i64, i64)>>,
    pub activeChatId: Option<String>,
}

impl TokenStatisticsDelegate {
    pub fn new() -> Self {
        Self {
            cumulativeInputTokens: 0,
            cumulativeOutputTokens: 0,
            currentWindowSize: 0,
            perRequestTokenCount: None,
            cumulativeInputTokensFlow: mutableStateFlow(0),
            cumulativeOutputTokensFlow: mutableStateFlow(0),
            currentWindowSizeFlow: mutableStateFlow(0),
            perRequestTokenCountFlow: mutableStateFlow(None),
            lastCurrentWindowSize: 0,
            cumulativeInputTokensByChatKey: HashMap::new(),
            cumulativeOutputTokensByChatKey: HashMap::new(),
            windows: Arc::new(Mutex::new(HashMap::new())),
            perRequestTokenCountByChatKey: HashMap::new(),
            activeChatId: None,
        }
    }

    fn chatKey(chatId: Option<&String>) -> String {
        chatId
            .cloned()
            .unwrap_or_else(|| "__DEFAULT_CHAT__".to_string())
    }

    fn isActiveKey(&self, key: &str) -> bool {
        key == Self::chatKey(self.activeChatId.as_ref())
    }

    fn refreshActiveFromCache(&mut self) {
        let key = Self::chatKey(self.activeChatId.as_ref());
        let input = self
            .cumulativeInputTokensByChatKey
            .get(&key)
            .copied()
            .unwrap_or(0);
        let output = self
            .cumulativeOutputTokensByChatKey
            .get(&key)
            .copied()
            .unwrap_or(0);
        let window = self.windowFlow(key.clone()).value().1.map_or(0, |snapshot| snapshot.0);
        let perRequest = self
            .perRequestTokenCountByChatKey
            .get(&key)
            .cloned()
            .flatten();
        self.cumulativeInputTokens = input;
        self.cumulativeOutputTokens = output;
        self.currentWindowSize = window;
        self.perRequestTokenCount = perRequest;
        self.cumulativeInputTokensFlow.set_value(input);
        self.cumulativeOutputTokensFlow.set_value(output);
        self.currentWindowSizeFlow.set_value(window);
        self.perRequestTokenCountFlow.set_value(perRequest);
        self.lastCurrentWindowSize = window;
    }

    #[allow(non_snake_case)]
    pub fn setupCollectors(&mut self) {}

    #[allow(non_snake_case)]
    pub fn setActiveChatId(&mut self, chatId: Option<String>) {
        self.activeChatId = chatId;
        self.refreshActiveFromCache();
    }

    #[allow(non_snake_case)]
    pub fn bindChatService(&mut self, chatId: Option<String>, service: &EnhancedAIService) {
        let key = Self::chatKey(chatId.as_ref());
        self.handlePerRequestCounts(key.clone(), service.getPerRequestTokenCounts());
        let mut delegate = self.clone();
        let flow = service.requestWindowEstimateFlow();
        // StateFlow replays its current snapshot when subscribed.
        flow.subscribe(move |estimate| {
            if let Some(snapshot) = estimate {
                delegate.handleRequestWindowEstimate(key.clone(), snapshot);
            }
        });
    }

    #[allow(non_snake_case)]
    fn handlePerRequestCounts(&mut self, key: String, counts: Option<(i64, i64)>) {
        if counts.is_some() {
            self.perRequestTokenCountByChatKey
                .insert(key.clone(), counts);
        } else {
            self.perRequestTokenCountByChatKey.remove(&key);
        }
        if self.isActiveKey(&key) {
            self.perRequestTokenCount = counts;
        }
    }

    #[allow(non_snake_case)]
    fn handleRequestWindowEstimate(&mut self, key: String, snapshot: WindowSnapshot) {
        self.windowFlow(key.clone()).update(|state| *state = (state.0 + 1, Some(snapshot)));
        if self.isActiveKey(&key) {
            self.currentWindowSize = snapshot.0;
            self.currentWindowSizeFlow.set_value(snapshot.0);
            self.lastCurrentWindowSize = snapshot.0;
        }
    }

    #[allow(non_snake_case)]
    pub fn resetTokenStatistics(&mut self, service: Option<&mut EnhancedAIService>) {
        self.cumulativeInputTokens = 0;
        self.cumulativeOutputTokens = 0;
        self.currentWindowSize = 0;
        self.perRequestTokenCount = None;
        self.cumulativeInputTokensFlow.set_value(0);
        self.cumulativeOutputTokensFlow.set_value(0);
        self.currentWindowSizeFlow.set_value(0);
        self.perRequestTokenCountFlow.set_value(None);
        self.lastCurrentWindowSize = 0;
        self.cumulativeInputTokensByChatKey.clear();
        self.cumulativeOutputTokensByChatKey.clear();
        let flows: Vec<_> = self.windows.lock().unwrap().values().cloned().collect();
        for flow in flows {
            flow.update(|state| *state = (state.0 + 1, None));
        }
        self.perRequestTokenCountByChatKey.clear();
        if let Some(service) = service {
            service.resetTokenCounters();
        }
    }

    #[allow(non_snake_case)]
    pub fn updateCumulativeStatistics(
        &mut self,
        chatId: Option<String>,
        serviceOverride: Option<&EnhancedAIService>,
    ) {
        let key = Self::chatKey(chatId.as_ref().or(self.activeChatId.as_ref()));
        if let Some(service) = serviceOverride {
            let currentInputTokens = service.getCurrentInputTokenCount();
            let currentOutputTokens = service.getCurrentOutputTokenCount();
            let newInput = self
                .cumulativeInputTokensByChatKey
                .get(&key)
                .copied()
                .unwrap_or(0)
                + currentInputTokens;
            let newOutput = self
                .cumulativeOutputTokensByChatKey
                .get(&key)
                .copied()
                .unwrap_or(0)
                + currentOutputTokens;
            self.cumulativeInputTokensByChatKey
                .insert(key.clone(), newInput);
            self.cumulativeOutputTokensByChatKey
                .insert(key.clone(), newOutput);
            if self.isActiveKey(&key) {
                self.cumulativeInputTokens = newInput;
                self.cumulativeOutputTokens = newOutput;
                self.cumulativeInputTokensFlow.set_value(newInput);
                self.cumulativeOutputTokensFlow.set_value(newOutput);
            }
        }
    }

    #[allow(non_snake_case)]
    pub fn setTokenCounts(
        &mut self,
        chatId: Option<String>,
        inputTokens: i64,
        outputTokens: i64,
        windowSize: i64,
    ) {
        self.setTokenCountsWithBreakdown(chatId, inputTokens, outputTokens, windowSize, None);
    }

    #[allow(non_snake_case)]
    pub fn setTokenCountsWithBreakdown(
        &mut self,
        chatId: Option<String>,
        inputTokens: i64,
        outputTokens: i64,
        windowSize: i64,
        breakdown: Option<ContextWindowBreakdown>,
    ) {
        let key = Self::chatKey(chatId.as_ref());
        self.storeCumulativeCounts(&key, inputTokens, outputTokens);
        self.handleRequestWindowEstimate(key, (windowSize, breakdown));
    }

    /// Navigation only restores displays. Publishing a snapshot here would invalidate
    /// an in-flight estimate even though the conversation did not change.
    pub(crate) fn restoreChatCounters(&mut self, key: String, inputTokens: i64, outputTokens: i64, persisted: i64) {
        self.storeCumulativeCounts(&key, inputTokens, outputTokens);
        if self.isActiveKey(&key) {
            let size = self.windowFlow(key).value().1.map_or(persisted, |snapshot| snapshot.0);
            self.currentWindowSize = size;
            self.currentWindowSizeFlow.set_value(size);
            self.lastCurrentWindowSize = size;
        }
    }

    fn storeCumulativeCounts(&mut self, key: &str, inputTokens: i64, outputTokens: i64) {
        self.cumulativeInputTokensByChatKey
            .insert(key.to_owned(), inputTokens);
        self.cumulativeOutputTokensByChatKey
            .insert(key.to_owned(), outputTokens);
        if self.isActiveKey(key) {
            self.cumulativeInputTokens = inputTokens;
            self.cumulativeOutputTokens = outputTokens;
            self.cumulativeInputTokensFlow.set_value(inputTokens);
            self.cumulativeOutputTokensFlow.set_value(outputTokens);
        }
    }

    #[allow(non_snake_case)]
    pub fn clearContextBreakdown(&self, chatId: Option<String>) {
        let key = Self::chatKey(chatId.as_ref().or(self.activeChatId.as_ref()));
        self.windowFlow(key).update(|state| *state = (state.0 + 1, None));
    }

    /// Shares a revision and an atomic window snapshot across workers for one chat.
    pub(crate) fn windowFlow(&self, key: String) -> MutableStateFlow<WindowState> {
        self.windows.lock().expect("window cache poisoned")
            .entry(key).or_insert_with(|| mutableStateFlow((0, None))).clone()
    }

    #[cfg(test)]
    fn getLastContextBreakdown(&self, chatId: Option<String>) -> Option<ContextWindowBreakdown> {
        let key = Self::chatKey(chatId.as_ref().or(self.activeChatId.as_ref()));
        self.windowFlow(key).value().1.and_then(|snapshot| snapshot.1)
    }

    #[allow(non_snake_case)]
    pub fn getCumulativeTokenCounts(&self, chatId: Option<String>) -> (i64, i64) {
        let key = Self::chatKey(chatId.as_ref().or(self.activeChatId.as_ref()));
        (
            self.cumulativeInputTokensByChatKey
                .get(&key)
                .copied()
                .unwrap_or(0),
            self.cumulativeOutputTokensByChatKey
                .get(&key)
                .copied()
                .unwrap_or(0),
        )
    }

    /// Use the same request window for the panel and automatic compression checks.
    pub(crate) fn contextWindowSize(&self, chatId: &str, persisted: i64) -> i64 {
        let live = self.getLastCurrentWindowSize(Some(chatId.to_owned()));
        if live > 0 { live } else { persisted }
    }

    #[allow(non_snake_case)]
    pub fn getLastCurrentWindowSize(&self, chatId: Option<String>) -> i64 {
        let key = Self::chatKey(chatId.as_ref().or(self.activeChatId.as_ref()));
        self.windowFlow(key).value().1.map_or(0, |snapshot| snapshot.0)
    }

    #[allow(non_snake_case)]
    pub fn currentWindowSizeFlow(&self) -> StateFlow<i64> {
        self.currentWindowSizeFlow.asStateFlow()
    }

    #[allow(non_snake_case)]
    pub fn cumulativeInputTokensFlow(&self) -> StateFlow<i64> {
        self.cumulativeInputTokensFlow.asStateFlow()
    }

    #[allow(non_snake_case)]
    pub fn cumulativeOutputTokensFlow(&self) -> StateFlow<i64> {
        self.cumulativeOutputTokensFlow.asStateFlow()
    }

    #[allow(non_snake_case)]
    pub fn perRequestTokenCountFlow(&self) -> StateFlow<Option<(i64, i64)>> {
        self.perRequestTokenCountFlow.asStateFlow()
    }
}

impl Default for TokenStatisticsDelegate {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod window_cache_sharing_tests {
    use super::*;

    #[test]
    fn worker_clone_estimates_reach_the_owning_delegate() {
        let mut owner = TokenStatisticsDelegate::new();
        let mut worker = owner.clone();
        let a = owner.windowFlow("chat-a".into());
        let cold = a.value();
        owner.restoreChatCounters("chat-a".into(), 10, 20, 123);
        assert_eq!(a.value(), cold, "navigation must preserve a pending estimate");
        let b = owner.windowFlow("chat-b".into());
        let cold = a.value();
        assert_eq!(owner.contextWindowSize("chat-a", 123), 123);
        worker.handleRequestWindowEstimate("chat-a".into(), (5000, None));
        assert!(!a.compare_and_set(cold, (0, Some((100, None)))));
        assert_eq!(a.value(), (1, Some((5000, None))));
        assert_eq!(b.value(), (0, None));
        assert_eq!(owner.contextWindowSize("chat-a", 123), 5000);
        assert_eq!(owner.contextWindowSize("chat-b", 123), 123);
        assert_eq!(owner.getLastCurrentWindowSize(Some("chat-a".into())), 5000);

        let mut compressionWorker = owner.clone();
        let expected = ContextWindowBreakdown {
            systemPromptTokens: 200,
            toolTokens: 300,
            fileTokens: 50,
            toolResultTokens: 150,
            conversationTokens: 100,
        };
        compressionWorker.setTokenCountsWithBreakdown(
            Some("chat-a".into()),
            10,
            20,
            800,
            Some(expected),
        );
        assert_eq!(owner.getLastCurrentWindowSize(Some("chat-a".into())), 800);
        assert_eq!(
            owner.getLastContextBreakdown(Some("chat-a".into())),
            Some(expected)
        );

        let mut resetter = owner.clone();
        resetter.resetTokenStatistics(None);
        assert_eq!(owner.getLastCurrentWindowSize(Some("chat-a".into())), 0);
        assert_eq!(owner.getLastContextBreakdown(Some("chat-a".into())), None);
    }
}
