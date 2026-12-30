import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';

enum _Interruption { transportError, eofWithoutCompleted, malformedFrame }

void main() {
  setUpAll(ClientLogger.initialize);

  for (final stateFirst in [true, false]) {
    test(
      'chat window pairs initial snapshots, stateFirst=$stateFirst',
      () async {
        final bridge = _LiveChatBridge()..deferMessages = stateFirst;
        final updates = <ChatWindowUpdate>[];
        final watch = ChatViewModel(
          bridge: bridge,
        ).watchChatWindow('chat-1').listen(updates.add);
        if (stateFirst) bridge.produce('first');
        await _drainEvents();
        expect(updates, isEmpty);
        bridge.deferMessages = false;
        if (stateFirst) {
          bridge.publishMessageDescriptor();
        } else {
          bridge.produce('first');
        }
        await _drainEvents();
        expect(updates.first.state!.currentChatId, 'chat-1');
        expect(updates.first.messages!.single.timestamp, 1);
        bridge.publishMessageDescriptor();
        await _drainEvents();
        expect(updates.last.state, isNull);
        await watch.cancel();
        await bridge.dispose();
      },
    );
  }

  for (final interrupted in [false, true]) {
    testWidgets(
      'authoritative completion releases the ${interrupted ? 'interrupted' : 'pending'} stream',
      (tester) async {
        final source = StreamController<MarkdownStreamEvent>();
        final state = StreamMarkdownRendererState();
        addTearDown(source.close);

        /// Keeps one renderer mounted while the final message replaces its stream.
        Widget surface({required bool complete}) => MaterialApp(
          home: Scaffold(
            body: StreamingStructuredMessageRenderer(
              parts: complete
                  ? const [
                      MessagePart(
                        partId: 'final',
                        sequence: 0,
                        kind: MessagePartKind.markdown,
                        content: 'authoritative final output',
                        toolCallId: null,
                        toolName: null,
                        attributes: {},
                      ),
                    ]
                  : const [],
              contentStream: complete ? null : source.stream,
              isComplete: complete,
              textColor: Colors.black,
              backgroundColor: Colors.white,
              showThinkingProcess: true,
              nodeGrouper: const NoopMarkdownNodeGrouper(),
              streamState: state,
              rendererId: 'final:chat-1:1',
              splitMarkdownContent: (content) async => [
                MarkdownStreamEvent.fromJson(_markdown('reset')),
                MarkdownStreamEvent.fromJson(_markdown('chunk', content)),
                MarkdownStreamEvent.fromJson(
                  _markdown('markdownBlockStart', null, 1),
                ),
                MarkdownStreamEvent.fromJson(
                  _markdown('markdownBlockChunk', content, 1),
                ),
                MarkdownStreamEvent.fromJson(_markdown('completed')),
              ],
            ),
          ),
        );

        await tester.pumpWidget(surface(complete: false));
        source.add(
          MarkdownStreamEvent.fromJson(_semantic('partial', snapshot: true)),
        );
        source.add(MarkdownStreamEvent.fromJson(_markdown('chunk', 'partial')));
        await _pumpOutput(tester);
        if (interrupted) {
          source.addError(StateError('remote disconnected'));
          await _pumpOutput(tester);
        }
        await tester.pumpWidget(surface(complete: true));
        await _pumpOutput(tester);
        expect(
          _rendered(tester).collectedContent.toString(),
          'authoritative final output',
        );
        expect(_rendered(tester).streamParsingCompletedSuccessfully, isTrue);
        expect(find.byType(StreamingCursor), findsNothing);
        expect(
          tester
              .widget<StreamMarkdownRenderer>(
                find.byType(StreamMarkdownRenderer),
              )
              .contentStream,
          isNull,
        );
        await tester.pumpWidget(const SizedBox.shrink());
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets(
    'embedded child observes live main-runtime messages while selection stays local',
    (tester) async {
      final bridge = _LiveChatBridge(incrementalDescriptors: true);
      final clients = GeneratedCoreProxyClients(bridge);
      final viewModel = ChatViewModel.withChatObservation(
        bridge: bridge,
        chat: clients.chatRuntimeHolderMainForSlot('embedded-chat:chat-1'),
        observationChat: clients.chatRuntimeHolderMain,
      );
      await viewModel.chatCore.switchChatLocal(chatId: 'chat-1');
      expect(bridge.calls.single.args, {
        '__core_instance_id': 'embedded-chat:chat-1',
        'chatId': 'chat-1',
      });
      final states = <ChatState>[];
      final stateWatch = viewModel.watchChatState('chat-1').listen(states.add);
      addTearDown(() async {
        await stateWatch.cancel();
        await bridge.dispose();
      });
      final messages = viewModel.watchMessages('chat-1');
      await tester.pumpWidget(_surface(messages));
      await _pumpOutput(tester);
      bridge.produce('first');
      await _pumpOutput(tester);
      expect(_rendered(tester).collectedContent.toString(), 'first');
      bridge.produce(' second');
      await _pumpOutput(tester);
      expect(_rendered(tester).collectedContent.toString(), 'first second');
      expect(states, hasLength(2));
      expect(
        states.every(
          (state) => state.currentChatId == 'chat-1' && state.isLoading,
        ),
        isTrue,
      );
      for (final request in bridge.watches.where(
        (watch) =>
            watch.propertyName == 'chatMessagesFlow' ||
            watch.propertyName == 'chatStateFlow',
      )) {
        expect(request.args, {'chatId': 'chat-1'});
      }
      expect(bridge.messageWatchOpenCount, 1);
      expect(bridge.cancelCalls, 0);
      await tester.pumpWidget(const SizedBox.shrink());
      expect(tester.takeException(), isNull);
    },
  );

  for (final interruption in _Interruption.values) {
    testWidgets(
      'offline snapshot stops the cursor after ${interruption.name} without completing the turn',
      (tester) async {
        final bridge = _LiveChatBridge();
        addTearDown(bridge.dispose);
        final states = bridge
            .watchStream(
              const CoreWatchRequest(
                requestId: 'offline-state',
                target: r'$core.internal',
                propertyName: 'chatStateFlow',
                args: {'chatId': 'chat-1'},
              ),
            )
            .listen((_) {});
        addTearDown(states.cancel);
        final messages = GeneratedCoreProxyClients(
          bridge,
        ).chatRuntimeHolderMain.chatMessagesFlow(chatId: 'chat-1');
        await tester.pumpWidget(_surface(messages));
        await _pumpOutput(tester);
        bridge.produce('already received');
        await _pumpOutput(tester);
        bridge.interrupt(interruption);
        bridge.publishMessageDescriptor(offlineSnapshot: true);
        await _pumpOutput(tester);

        expect(
          _rendered(tester).collectedContent.toString(),
          'already received',
        );
        expect(_rendered(tester).streamParsingCompletedSuccessfully, isFalse);
        expect(
          tester
              .widget<StreamMarkdownRenderer>(
                find.byType(StreamMarkdownRenderer),
              )
              .isStreaming,
          isFalse,
        );
        expect(find.byType(StreamingCursor), findsNothing);
        expect(bridge.backendRunning, isTrue);
        expect(bridge.cancelCalls, 0);
        expect(bridge.messageWatchOpenCount, 1);

        bridge.produce(' after reconnect');
        await _pumpOutput(tester);
        expect(
          _rendered(tester).collectedContent.toString(),
          'already received after reconnect',
        );
        expect(bridge.messageWatchOpenCount, 2);
        expect(
          tester
              .widget<StreamMarkdownRenderer>(
                find.byType(StreamMarkdownRenderer),
              )
              .isStreaming,
          isTrue,
        );
        await tester.pumpWidget(const SizedBox.shrink());
        expect(tester.takeException(), isNull);
      },
    );

    test(
      'live chat resumes on its next descriptor after ${interruption.name}, without cancelling AI',
      () async {
        final bridge = _LiveChatBridge();
        final observer = _ChatObserver(bridge)..start();
        addTearDown(() async {
          await observer.dispose();
          await bridge.dispose();
        });
        await _drainEvents();
        bridge.produce('before');
        await _drainEvents();
        expect(observer.text, 'before');
        expect(bridge.messageWatchOpenCount, 1);

        bridge.interrupt(interruption);
        await _drainEvents();
        // The independent producer and state watch are not cancelled by a
        // failure of the message watch. Its next persisted message descriptor
        // must reopen the physical watch and replay a fresh snapshot.
        bridge.produce(' after');
        await _drainEvents();
        expect(bridge.producerTicks, 2);
        expect(observer.stateProgress, [1, 2]);
        expect(bridge.cancelCalls, 0);
        expect(bridge.backendRunning, isTrue);
        expect(observer.text, 'before after');
        expect(observer.outputDone, isFalse);
        expect(bridge.messageWatchOpenCount, 2);
        expect(observer.errors, hasLength(1));

        bridge.produce(' still running');
        await _drainEvents();
        expect(observer.text, 'before after still running');
        expect(bridge.messageWatchOpenCount, 2);
      },
    );

    for (final immediateDescriptor in [false, true]) {
      testWidgets(
        'chat surface resumes after ${interruption.name} on a ${immediateDescriptor ? 'immediate' : 'later'} message delta without duplicate text',
        (tester) async {
          final bridge = _LiveChatBridge(incrementalDescriptors: true);
          final stateProgress = <int>[];
          final states = bridge
              .watchStream(
                const CoreWatchRequest(
                  requestId: 'widget-state',
                  target: r'$core.internal',
                  propertyName: 'chatStateFlow',
                  args: {'chatId': 'chat-1'},
                ),
              )
              .listen((event) {
                stateProgress.add((event.value as Map)['progress'] as int);
              });
          addTearDown(() async {
            await states.cancel();
            await bridge.dispose();
          });
          final messages = GeneratedCoreProxyClients(
            bridge,
          ).chatRuntimeHolderMain.chatMessagesFlow(chatId: 'chat-1');
          await tester.pumpWidget(_surface(messages));
          await _pumpOutput(tester);
          bridge.produce('before');
          await _pumpOutput(tester);
          expect(_rendered(tester).collectedContent.toString(), 'before');
          expect(
            find.textContaining('before', findRichText: true),
            findsWidgets,
          );

          bridge.interrupt(interruption);
          if (!immediateDescriptor) {
            await _pumpOutput(tester);
            if (interruption == _Interruption.eofWithoutCompleted) {
              expect(find.textContaining('Core watch closed'), findsNothing);
              expect(_rendered(tester).collectedContent.toString(), 'before');
            }
          }
          bridge.produce(' after');
          await _pumpOutput(tester);
          // Use actual generated delta decoding plus the production renderer,
          // rather than forcing a new stream into the widget by hand.
          expect(bridge.producerTicks, 2);
          expect(stateProgress, [1, 2]);
          expect(bridge.backendRunning, isTrue);
          expect(bridge.cancelCalls, 0);
          final rendererState = _rendered(tester);
          expect(rendererState.collectedContent.toString(), 'before after');
          expect(rendererState.nodes, hasLength(1));
          expect(rendererState.nodes.single.content.toString(), 'before after');
          expect(
            find.textContaining('before after', findRichText: true),
            findsWidgets,
          );
          expect(bridge.messageWatchOpenCount, 2);
          expect(
            tester
                .widget<StreamMarkdownRenderer>(
                  find.byType(StreamMarkdownRenderer),
                )
                .isStreaming,
            isTrue,
          );

          bridge.produce(' still running');
          await _pumpOutput(tester);
          expect(
            rendererState.collectedContent.toString(),
            'before after still running',
          );
          expect(bridge.messageWatchOpenCount, 2);
          expect(tester.takeException(), isNull);
          await tester.pumpWidget(const SizedBox());
        },
      );
    }
  }

  test(
    'normal Completed stays cached and never restarts the producer',
    () async {
      final bridge = _LiveChatBridge();
      final observer = _ChatObserver(bridge)..start();
      addTearDown(() async {
        await observer.dispose();
        await bridge.dispose();
      });
      await _drainEvents();
      bridge.produce('finished');
      await _drainEvents();
      bridge.complete();
      await _drainEvents();
      final completedStream = observer.currentStream;

      bridge.publishMessageDescriptor();
      await _drainEvents();
      expect(identical(observer.currentStream, completedStream), isTrue);
      expect(observer.text, 'finished');
      expect(observer.outputDone, isTrue);
      expect(observer.errors, isEmpty);
      expect(bridge.messageWatchOpenCount, 1);
      expect(bridge.cancelCalls, 0);
    },
  );

  test('an idle live stream is not treated as disconnected', () async {
    final bridge = _LiveChatBridge();
    final observer = _ChatObserver(bridge)..start();
    addTearDown(() async {
      await observer.dispose();
      await bridge.dispose();
    });
    await _drainEvents();
    final stream = observer.currentStream;
    bridge.publishMessageDescriptor();
    await _drainEvents();
    expect(identical(observer.currentStream, stream), isTrue);
    expect(observer.outputDone, isFalse);
    expect(observer.errors, isEmpty);
    expect(bridge.messageWatchOpenCount, 1);
    expect(bridge.cancelCalls, 0);
  });
}

/// Reads the state owned by the mounted Markdown part.
StreamMarkdownRendererState _rendered(WidgetTester tester) => tester
    .widget<StreamMarkdownRenderer>(find.byType(StreamMarkdownRenderer))
    .state!;

/// Mounts one response using the same snapshot and stream as a chat row.
Widget _surface(Stream<List<ChatMessage>> messages) => MaterialApp(
  home: Scaffold(
    body: StreamBuilder<List<ChatMessage>>(
      stream: messages,
      builder: (context, snapshot) {
        if (!snapshot.hasData) return const SizedBox();
        final message = snapshot.requireData.single;
        return StreamingStructuredMessageRenderer(
          parts: message.parts,
          contentStream: message.contentStream,
          isComplete: message.completedAt > 0,
          showThinkingProcess: true,
          nodeGrouper: const NoopMarkdownNodeGrouper(),
          textColor: Colors.black,
          backgroundColor: Colors.white,
          rendererId: 'chat-1:1',
          streamState: StreamMarkdownRendererState(),
          splitMarkdownContent: (_) async => <MarkdownStreamEvent>[],
        );
      },
    ),
  ),
);

Future<void> _pumpOutput(WidgetTester tester) async {
  for (var i = 0; i < 4; i += 1) {
    await tester.pump(const Duration(milliseconds: 250));
  }
}

Future<void> _drainEvents() async {
  for (var i = 0; i < 8; i += 1) {
    await Future<void>.delayed(Duration.zero);
  }
}

/// Exercises the real generated chat-flow decoder and embedded stream cache.
/// The observer switches subscriptions only when the descriptor gives it a new
/// stream instance, matching the streaming renderer's didUpdateWidget behavior.
class _ChatObserver {
  _ChatObserver(this.bridge);

  final _LiveChatBridge bridge;
  StreamSubscription<List<ChatMessage>>? _messages;
  StreamSubscription<CoreEvent>? _states;
  StreamSubscription<MarkdownStreamEvent>? _output;
  Stream<MarkdownStreamEvent>? currentStream;
  final List<Object> errors = [];
  final List<int> stateProgress = [];
  String text = '';
  bool outputDone = false;

  void start() {
    _messages = GeneratedCoreProxyClients(bridge).chatRuntimeHolderMain
        .chatMessagesFlow(chatId: 'chat-1')
        .listen((messages) {
          final stream = messages.single.contentStream!;
          if (identical(currentStream, stream)) return;
          unawaited(_output?.cancel());
          currentStream = stream;
          outputDone = false;
          _output = stream.listen(
            (event) {
              if (event.eventType == 'reset') text = '';
              if (event.eventType == 'chunk') text += event.value ?? '';
            },
            onError: (Object error, StackTrace _) => errors.add(error),
            onDone: () {
              if (identical(currentStream, stream)) outputDone = true;
            },
          );
        });
    _states = bridge
        .watchStream(
          const CoreWatchRequest(
            requestId: 'test-state',
            target: r'$core.internal',
            propertyName: 'chatStateFlow',
            args: {'chatId': 'chat-1'},
          ),
        )
        .listen((event) {
          stateProgress.add((event.value as Map)['progress'] as int);
        });
  }

  Future<void> dispose() async {
    await _messages?.cancel();
    await _states?.cancel();
    await _output?.cancel();
  }
}

/// A deterministic backend with independently owned producer and watch channels.
/// Fault injection closes/corrupts only the message watch, never the producer.
class _LiveChatBridge extends OperitRuntimeBridge {
  _LiveChatBridge({this.incrementalDescriptors = false});

  final calls = <CoreCallRequest>[];
  final watches = <CoreWatchRequest>[];
  final bool incrementalDescriptors;
  bool _descriptorPublished = false;
  bool deferMessages = false;
  static const streamId = 'chat-message-stream:chat-1:1';
  final _messages = StreamController<CoreEvent>();
  final _states = StreamController<CoreEvent>();
  final List<StreamController<CoreEvent>> _outputs = [];
  CoreWatchRequest? _messagesRequest;
  CoreWatchRequest? _stateRequest;
  CoreWatchRequest? _outputRequest;
  int producerTicks = 0;
  int messageWatchOpenCount = 0;
  int cancelCalls = 0;
  bool backendRunning = true;
  String _content = '';

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    watches.add(request);
    switch (request.propertyName) {
      case 'chatMessagesFlow':
        _messagesRequest = request;
        publishMessageDescriptor();
        return _messages.stream;
      case 'chatStateFlow':
        _stateRequest = request;
        return _states.stream;
      case 'openCoreStream':
        messageWatchOpenCount += 1;
        _outputRequest = request;
        final controller = StreamController<CoreEvent>();
        _outputs.add(controller);
        controller.add(
          _event(request, 'Changed', _semantic(_content, snapshot: true)),
        );
        controller.add(_event(request, 'Changed', _markdown('reset')));
        controller.add(
          _event(request, 'Changed', _markdown('markdownBlockStart', null, 1)),
        );
        if (_content.isNotEmpty) {
          controller.add(
            _event(request, 'Changed', _markdown('chunk', _content)),
          );
          controller.add(
            _event(
              request,
              'Changed',
              _markdown('markdownBlockChunk', _content, 1),
            ),
          );
        }
        return controller.stream;
      default:
        throw StateError('Unexpected watch ${request.propertyName}');
    }
  }

  void produce(String chunk) {
    if (!backendRunning) throw StateError('Producer has finished');
    producerTicks += 1;
    _content += chunk;
    if (_outputs.isNotEmpty && !_outputs.last.isClosed) {
      _outputs.last.add(_event(_outputRequest!, 'Changed', _semantic(chunk)));
      _outputs.last.add(
        _event(_outputRequest!, 'Changed', _markdown('chunk', chunk)),
      );
      _outputs.last.add(
        _event(
          _outputRequest!,
          'Changed',
          _markdown('markdownBlockChunk', chunk, 1),
        ),
      );
    }
    _states.add(
      _event(_stateRequest!, 'Changed', {
        'currentChatId': 'chat-1',
        'chatExists': true,
        'currentChatTitle': 'Child',
        'currentWorkspacePath': null,
        'isLoading': true,
        'inputProcessingState': {
          'Receiving': {'message': 'Streaming'},
        },
        'hasOlderDisplayHistory': false,
        'hasNewerDisplayHistory': false,
        'isLoadingDisplayWindow': false,
        'pendingQueueMessages': [],
        'isPendingQueueExpanded': false,
        'toolPermissionRequests': [],
        'progress': producerTicks,
      }),
    );
    publishMessageDescriptor();
  }

  void interrupt(_Interruption interruption) {
    switch (interruption) {
      case _Interruption.transportError:
        _outputs.last.addError(
          StateError('Injected message-watch interruption'),
        );
      case _Interruption.eofWithoutCompleted:
        unawaited(_outputs.last.close());
      case _Interruption.malformedFrame:
        _outputs.last.add(
          CoreEvent.raw(
            requestId: _outputRequest!.requestId,
            target: _outputRequest!.target,
            propertyName: _outputRequest!.propertyName,
            kind: 'Changed',
            valueBytes: Uint8List.fromList([0xc1]),
            decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
          ),
        );
    }
  }

  void complete() {
    backendRunning = false;
    _outputs.last.add(_event(_outputRequest!, 'Completed', null));
    unawaited(_outputs.last.close());
  }

  /// Publishes either the producer descriptor or a stale local persistence snapshot.
  void publishMessageDescriptor({bool offlineSnapshot = false}) {
    if (deferMessages) return;
    if (incrementalDescriptors && _descriptorPublished && !offlineSnapshot) {
      _messages.add(
        _event(_messagesRequest!, 'Delta', {
          r'$coreDelta': [
            {
              'op': 'set',
              'path': [0, 'outputTokens'],
              'value': producerTicks,
            },
          ],
        }),
      );
      return;
    }
    _descriptorPublished = true;
    _messages.add(
      _event(_messagesRequest!, 'Snapshot', [
        {
          'sender': 'ai',
          'parts': [if (offlineSnapshot) _part(_content)],
          'timestamp': 1,
          'roleName': '',
          'selectedVariantIndex': 0,
          'variantCount': 1,
          'provider': '',
          'modelName': '',
          'inputTokens': 0,
          'outputTokens': producerTicks,
          'cachedInputTokens': 0,
          'sentAt': 0,
          'outputDurationMs': 0,
          'waitDurationMs': 0,
          'completedAt': backendRunning ? 0 : 1,
          'displayMode': 'NORMAL',
          'isFavorite': false,
          'pluginExtensions': <String, Object?>{},
          'contentStream': offlineSnapshot
              ? null
              : {
                  r'$coreStream': {
                    'streamId': streamId,
                    'target': r'$core.stream.open',
                    'propertyName': 'openCoreStream',
                    'args': {'streamId': streamId},
                  },
                },
        },
      ]),
    );
  }

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) {
    calls.add(request);
    if (request.methodName == 'switchChatLocal') {
      return Future.value(encodeCoreLink({'Ok': null}));
    }
    if (request.methodName == 'cancelMessage') cancelCalls += 1;
    throw StateError(
      'No model or cancellation calls should be made during watch recovery',
    );
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  Future<void> dispose() async {
    await _messages.close();
    await _states.close();
    for (final output in _outputs) {
      if (!output.isClosed) await output.close();
    }
  }
}

CoreEvent _event(CoreWatchRequest request, String kind, Object? value) =>
    CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: kind,
      valueBytes: encodeCoreLink(value),
      decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
    );

/// Identifies the Markdown part in both stored and streamed snapshots.
Map<String, Object?> _part(String content) => MessagePart(
  partId: 'chat-1',
  sequence: 0,
  kind: MessagePartKind.markdown,
  content: content,
  toolCallId: null,
  toolName: null,
  attributes: const {},
).toJson();

/// Announces the current part on open and only its appended text thereafter.
Map<String, Object?> _semantic(String text, {bool snapshot = false}) => {
  ..._markdown(
    'messageEvent',
    jsonEncode({
      'type': snapshot ? 'part' : 'text_delta',
      'data': snapshot
          ? _part(text)
          : {'partId': 'chat-1', 'kind': 'markdown', 'text': text},
    }),
  ),
  'chatId': _LiveChatBridge.streamId,
};

Map<String, Object?> _markdown(String type, [String? value, int? blockId]) => {
  'chatId': 'chat-1',
  'type': type,
  'value': value,
  'id': null,
  'blockId': blockId,
  'inlineId': null,
  'parentBlockId': null,
  'nodeType': null,
  'headerLevel': null,
  'xml': null,
};
