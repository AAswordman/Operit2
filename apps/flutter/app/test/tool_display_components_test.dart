import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/ChatMessageExtent.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/ui/features/chat/components/part/ToolDisplayComponents.dart';

/// Verifies the established XML tool display normalization.
void main() {
  testWidgets('only a manually toggled tool keeps its offscreen state', (
    tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await tester.pumpWidget(
      MaterialApp(
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: ListView.builder(
            controller: scroll,
            itemCount: 120,
            itemBuilder: (_, index) => ToolCallRow(
              presentation: ToolPresentation.fromCall(
                'read_$index',
                '<param name="path">README.md</param>',
                result: 'Contents $index',
                isSuccess: true,
              ),
              isStreaming: false,
            ),
          ),
        ),
      ),
    );
    final first = tester.element(find.byType(ToolCallRow).first);
    final second = tester.element(find.byType(ToolCallRow).at(1));
    await tester.tap(find.text('read_0'));
    await tester.pumpAndSettle();
    scroll.jumpTo(scroll.position.maxScrollExtent);
    await tester.pumpAndSettle();
    expect(first.mounted, isTrue);
    expect(second.mounted, isFalse);
    scroll.jumpTo(0);
    await tester.pumpAndSettle();
    expect(tester.element(find.byType(ToolCallRow).first), same(first));
    expect(find.byKey(const ValueKey('tool-details')), findsOneWidget);
  });

  testWidgets('tool records expose independent status and disclosure actions', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final extent = ChatMessageExtent();

    /// Keeps a real message row around each tool status update.
    Widget app({bool streaming = false}) => MaterialApp(
      locale: const Locale('en'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: ChatMessageExtentBox(
          extent: extent,
          child: Column(
            children: [
              const Text('Earlier reply'),
              ToolCallRow(
                presentation: ToolPresentation.fromCall(
                  'read_file',
                  '<param name="path">README.md</param>',
                  result: 'File contents',
                  isSuccess: true,
                ),
                isStreaming: streaming,
              ),
              ToolCallRow(
                presentation: ToolPresentation.fromCall('get_time', ''),
                isStreaming: false,
              ),
              const Text('Latest reply'),
            ],
          ),
        ),
      ),
    );

    await tester.pumpWidget(app());
    final read = tester.getSemantics(find.text('read_file'));
    final time = tester.getSemantics(find.text('get_time'));
    final readData = read.getSemanticsData();
    expect(read.id, isNot(time.id));
    expect(readData.value, 'Completed');
    expect(readData.hasFlag(SemanticsFlag.isButton), isTrue);
    expect(readData.hasFlag(SemanticsFlag.hasExpandedState), isTrue);
    expect(readData.hasFlag(SemanticsFlag.isExpanded), isFalse);
    expect(find.semantics.byLabel('Earlier reply'), findsOneWidget);
    expect(find.semantics.byLabel('Latest reply'), findsOneWidget);
    tester.binding.pipelineOwner.semanticsOwner!.performAction(
      read.id,
      SemanticsAction.tap,
    );
    await tester.pumpAndSettle();
    expect(
      tester
          .getSemantics(find.text('read_file'))
          .getSemanticsData()
          .hasFlag(SemanticsFlag.isExpanded),
      isTrue,
    );
    await tester.pumpWidget(app(streaming: true));
    await tester.pump(const Duration(milliseconds: 200));
    final running = tester.getSemantics(find.text('read_file'));
    expect(running.id, read.id);
    expect(
      running.getSemanticsData().value,
      AppLocalizations.of(
        tester.element(find.byType(ToolCallRow).first),
      )!.toolRunning,
    );
    await tester.pumpWidget(const SizedBox());
    extent.dispose();
    semantics.dispose();
  });

  test('shows the concrete package tool carried by package_proxy', () {
    final display = normalizeToolDisplayForStrictProxy(
      'package_proxy',
      '<param name="tool_name">browser:snapshot</param>'
          '<param name="params">{"include_screenshot":true,"limit":20}</param>',
    );

    expect(display.toolName, 'browser:snapshot');
    expect(
      display.params,
      '<param name="include_screenshot">true</param>\n'
      '<param name="limit">20</param>',
    );
  });

  test('shows canonical typed package parameters in structured display', () {
    final presentation = ToolPresentation.fromStructuredCall(
      'package_proxy',
      core_proxy.ToolCallArguments(
        values: {
          'tool_name': core_proxy.ToolArgumentValue.string(
            text: 'super_admin:terminal',
          ),
          'params': core_proxy.ToolArgumentValue.object(
            fields: core_proxy.ToolCallArguments(
              values: {
                'command': core_proxy.ToolArgumentValue.string(text: 'pwd'),
                'options': core_proxy.ToolArgumentValue.object(
                  fields: core_proxy.ToolCallArguments(
                    values: {
                      'quiet': core_proxy.ToolArgumentValue.boolean(
                        enabled: true,
                      ),
                    },
                  ),
                ),
              },
            ),
          ),
        },
      ),
      callId: 'call-1',
      detailsUnavailableStatus: 'Tool details temporarily unavailable',
    );

    expect(presentation.toolName, 'super_admin:terminal');
    expect(presentation.parameters?.values['command']?.text, 'pwd');
    expect(
      presentation.parameters?.values['options']?.fields?.values['quiet']?.tag,
      'boolean',
    );
    expect(presentation.detailsStatus, isNull);
  });

  test(
    'marks noncanonical package parameters unavailable without parsing text',
    () {
      final presentation = ToolPresentation.fromStructuredCall(
        'package_proxy',
        core_proxy.ToolCallArguments(
          values: {
            'tool_name': core_proxy.ToolArgumentValue.string(
              text: 'super_admin:terminal',
            ),
            'params': core_proxy.ToolArgumentValue.string(text: 'not-json'),
          },
        ),
        callId: 'call-2',
        detailsUnavailableStatus: 'Tool details temporarily unavailable',
      );

      expect(presentation.toolName, 'super_admin:terminal');
      expect(presentation.parameters, isNull);
      expect(
        presentation.detailsStatus,
        'Tool details temporarily unavailable',
      );
    },
  );

  test('JSON proxy parameters preserve scripts and nested types', () {
    const content =
        'python3 - <<\'PY\'\nprint("&lt;tag&gt; \\"quoted\\"")  \nPY\n\n';
    final expected = <String, Object?>{
      'command': content,
      'enabled': true,
      'nested': {
        'items': [1, null, '0012'],
      },
    };
    for (final name in ['package_proxy', 'proxy']) {
      final display = normalizeToolDisplayForStrictProxy(
        name,
        '<param name="tool_name">files:write</param>'
        '<param name="params">${escapeXmlText(jsonEncode(expected))}</param>',
      );
      expect(display.toolName, 'files:write');
      final parameters = extractToolParamMap(display.params);
      expect(parameters['command'], content);
      expect(parameters['enabled'], 'true');
      expect(jsonDecode(parameters['nested']!), expected['nested']);
    }
  });

  test('keeps YAML and malformed proxy envelopes readable as submitted', () {
    for (final payload in ['command: echo hello', '[1, 2]', '{"command":']) {
      for (final name in ['package_proxy', 'proxy']) {
        final markup =
            '<param name="tool_name">files:write</param>'
            '<param name="params">$payload</param>';
        final display = normalizeToolDisplayForStrictProxy(name, markup);
        expect(display.toolName, name);
        expect(display.params, markup);
      }
    }
  });

  test('keeps direct tool names and XML parameters', () {
    final display = normalizeToolDisplayForStrictProxy(
      'read_file',
      '<param name="path">README.md</param>',
    );

    expect(display.toolName, 'read_file');
    expect(display.params, '<param name="path">README.md</param>');
  });
}
