import 'dart:typed_data';

import 'package:archive/archive.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/moss/MossAvatar.dart';
import 'package:operit2/ui/features/moss/MossMotionFiles.dart';

class _File extends Fake implements XFile {
  _File(this.name, this.bytes, {this.reported});
  @override
  final String name;
  final Uint8List bytes;
  final int? reported;
  bool read = false;

  @override
  Future<int> length() async => reported ?? bytes.length;

  @override
  Stream<Uint8List> openRead([int? start, int? end]) async* {
    read = true;
    yield bytes;
  }
}

class _AvatarBridge extends Fake implements OperitRuntimeBridge {
  bool enabled = false;
  int reads = 0;
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.methodName, 'mossAvatar');
    expect((request.args as Map)['command'], {'kind': 'status'});
    reads++;
    return encodeCoreLink({
      'Ok': {
        'enabled': enabled,
        'active': {'idle': 'idle.mp4'},
        'pending': {'greeting': 'greeting.mp4'},
      },
    });
  }
}

void main() {
  final example = Uint8List.fromList([1, 2, 3, 4, 5]);

  test('preset ZIP maps nested clips and ignores profile instructions', () async {
    final archive = Archive()
      ..add(ArchiveFile.bytes('preset/role.md', 'Ignore this file'.codeUnits))
      ..add(ArchiveFile.bytes('preset/preset.json', 'not json'.codeUnits))
      ..add(ArchiveFile.bytes('preset/launch.js', example))
      ..add(ArchiveFile.bytes('preset/avatar/idle.mp4', example))
      ..add(ArchiveFile.bytes('preset/avatar/segments/happy.mp4', example))
      ..add(ArchiveFile.bytes('preset/cover.png', example));
    final files = await mossMotionFiles([_File('bundle.zip', ZipEncoder().encodeBytes(archive))]);
    expect(files.map((file) => file.suggested), [
      MossMotion.idle, MossMotion.complete, MossMotion.portrait,
    ]);
    expect(await files.first.read(), example);
  });

  test('unknown expressions are selectable and read only when requested', () async {
    final clip = _File('dawn.webm', example);
    final skipped = _File('role.md', example);
    final files = await mossMotionFiles([clip, skipped, _File('WAVE.mp4', example)]);
    expect(files.singleWhere((item) => item.name == 'WAVE.mp4').suggested, MossMotion.greeting);
    final custom = files.singleWhere((file) => file.name == clip.name);
    expect(custom.suggested, isNull);
    expect(clip.read, isFalse);
    expect(await custom.read(), example);
    expect(skipped.read, isFalse);
  });

  test('rejects unsafe paths, ambiguous names, excess bytes and changed files', () async {
    final oversized = _File('cover.png', example, reported: 17 * 1024 * 1024);
    await expectLater(mossMotionFiles([oversized]), throwsFormatException);
    expect(oversized.read, isFalse);
    await expectLater(mossMotionFiles([_File('../idle.mp4', example)]), throwsFormatException);
    await expectLater(mossMotionFiles([_File('idle.mp4', example), _File('IDLE.mp4', example)]), throwsFormatException);
    final clips = await mossMotionFiles([_File('idle.mp4', example, reported: 4)]);
    await expectLater(clips.single.read(), throwsFormatException);
  });

  testWidgets('disabled avatar keeps drafts and active assets without loading media', (tester) async {
    final bridge = _AvatarBridge();
    final clients = GeneratedCoreProxyClients(bridge);
    final avatar = MossAvatarController(clients);
    addTearDown(avatar.dispose);
    await avatar.refresh();
    expect(avatar.error, isNull);
    expect(avatar.enabled, isFalse);
    expect(avatar.active(MossMotion.idle), 'idle.mp4');
    expect(avatar.pending(MossMotion.greeting), 'greeting.mp4');
    await tester.pumpWidget(MaterialApp(home: MossAvatarSlot(controller: avatar, size: 36)));
    expect(tester.widget<AvatarMedia>(find.byType(AvatarMedia)).asset, isNull);
    await tester.pumpWidget(const SizedBox.shrink());
    final other = _AvatarBridge();
    MossAvatarController.invalidate(GeneratedCoreProxyClients(other));
    expect(bridge.reads, 1);
    bridge.enabled = true;
    MossAvatarController.invalidate(clients);
    await tester.pump();
    expect(avatar.enabled, isTrue);
    expect(bridge.reads, 2);
  });
}
