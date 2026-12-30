const labels = {
 zh: { title: "允许显示在其他应用上层", detail: "语音助理需要悬浮窗权限，收起后可继续操作上半屏。", grant: "前往设置", cancel: "关闭", unsupported: "此设备不支持系统悬浮窗",
   calls:(n: number) => `调用工具 ${n} 次`,
   thinking:'思考', call:'调用工具', result:'工具结果', failure:'工具出错',
   half:'半屏', full:'全屏', screen:'识屏', capturing:'截屏中', preparing:'发送中',
   expand:'展开为半屏', ready:'等待提问', speaking:'正在朗读', done:'本轮已结束', error:'语音助理出错',
   preview:'查看截图', private:'仅本次使用，尚未发送', remove:'移除截图', back:'返回助理', send:'发送图文', textOnly:'只发文字', ask:'想问屏幕上的什么？', check:'转写后可以确认或移除截图', stopping:'停止中',
   listen:'我在听', transcribe:'正在识别你的话…', think:'正在思考…', again:'我没听清，再说一次吧', missing:'请先打开一个对话', empty:'这次没有收到回答',
   start:'轻触说话', next:'继续提问', finish:'说完了', stop:'停止', interrupt:'打断并说话', close:'关闭助理', mute:'关闭朗读', unmute:'开启朗读' },
 en: { title: "Display over other apps", detail: "Allow the assistant to float above your apps. Collapse it to use the top half of the screen.", grant: "Open settings", cancel: "Close", unsupported: "This device does not support system overlays.",
   calls:(n: number) => `Tool calls · ${n}`,
   thinking:'Reasoning', call:'Tool call', result:'Tool result', failure:'Tool error',
   half:'Half', full:'Full', screen:'Screen', capturing:'Capturing', preparing:'Sending',
   expand:'Expand to half screen', ready:'Ready for a question', speaking:'Reading aloud', done:'Response complete', error:'Assistant error',
   preview:'View screenshot', private:'For this question only · Not sent', remove:'Remove screenshot', back:'Back', send:'Send both', textOnly:'Send text', ask:'Ask about your screen', check:'Review before sending.', stopping:'Stopping',
   listen:'I’m listening', transcribe:'Transcribing…', think:'Thinking…', again:'I didn’t catch that. Try again.', missing:'Open a chat first', empty:'No reply received',
   start:'Tap to speak', next:'Ask a follow-up', finish:'Done speaking', stop:'Stop', interrupt:'Interrupt and speak', close:'Close assistant', mute:'Mute replies', unmute:'Read replies aloud' },
 fr: { title: "Superposition d’écran", detail: "Autorisez l’assistant à s’afficher sur vos applis. Réduisez-le pour utiliser la moitié haute.", grant: "Réglages", cancel: "Fermer", unsupported: "Cet appareil ne prend pas en charge la superposition.",
   calls:(n: number) => `Appels d’outils · ${n}`,
   thinking:'Réflexion', call:'Appel d’outil', result:'Résultat', failure:'Erreur de l’outil',
   half:'Réduire', full:'Agrandir', screen:'Écran', capturing:'Capture', preparing:'Envoi',
   expand:'Ouvrir en demi-écran', ready:'En attente d’une question', speaking:'Lecture à voix haute', done:'Réponse terminée', error:'Erreur de l’assistant',
   preview:'Voir la capture', private:'Pour cette question · Non envoyée', remove:'Retirer la capture', back:'Retour', send:'Tout envoyer', textOnly:'Texte seul', ask:'Une question sur cet écran ?', check:'Vérifiez la capture avant l’envoi.', stopping:'Arrêt',
   listen:'Je vous écoute', transcribe:'Transcription…', think:'Je réfléchis…', again:'Je n’ai pas compris. Réessayez.', missing:'Ouvrez une conversation', empty:'Aucune réponse reçue',
   start:'Touchez pour parler', next:'Continuer', finish:'J’ai fini', stop:'Arrêter', interrupt:'Interrompre et parler', close:'Fermer', mute:'Désactiver la lecture', unmute:'Activer la lecture' },
 ru: { title: "Поверх других приложений", detail: "Дайте разрешение и сверните помощника, чтобы работать в верхней половине экрана.", grant: "Настройки", cancel: "Закрыть", unsupported: "Устройство не поддерживает плавающие окна.",
   calls:(n: number) => `Вызовы инструментов · ${n}`,
   thinking:'Размышления', call:'Вызов инструмента', result:'Результат', failure:'Ошибка инструмента',
   half:'Свернуть', full:'Раскрыть', screen:'Экран', capturing:'Снимок', preparing:'Отправка',
   expand:'Развернуть на половину экрана', ready:'Ожидаю вопрос', speaking:'Читаю ответ вслух', done:'Ответ завершён', error:'Ошибка помощника',
   preview:'Смотреть снимок', private:'Только для этого вопроса · Не отправлен', remove:'Убрать снимок', back:'Назад', send:'Отправить', textOnly:'Только текст', ask:'Что на экране вас интересует?', check:'Проверьте снимок перед отправкой.', stopping:'Остановка',
   listen:'Я слушаю', transcribe:'Распознаю речь…', think:'Думаю…', again:'Не расслышал. Повторите ещё раз.', missing:'Сначала откройте чат', empty:'Ответ не получен',
   start:'Нажмите и говорите', next:'Задать ещё вопрос', finish:'Готово', stop:'Остановить', interrupt:'Прервать и говорить', close:'Закрыть', mute:'Выключить озвучку', unmute:'Включить озвучку' }
};

/** Resolves the current host locale for the overlay and its permission prompt. */
export function strings() {
  return labels[getLang().split(/[-_]/)[0] as keyof typeof labels];
}
