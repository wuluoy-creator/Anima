import 'package:anima/main.dart';
import 'package:anima/src/rust/api/companion.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

Finder _byKey(String key) => find.byKey(Key(key));

Future<void> _waitUntil(
  WidgetTester tester,
  bool Function() ready,
  String description,
) async {
  final timer = Stopwatch()..start();
  while (!ready()) {
    if (timer.elapsed > const Duration(seconds: 12)) {
      fail('Timed out waiting for $description');
    }
    await Future<void>.delayed(const Duration(milliseconds: 30));
    await tester.pump();
  }
}

Future<void> _waitFor(WidgetTester tester, Finder finder) async {
  await _waitUntil(tester, () => finder.evaluate().isNotEmpty, '$finder');
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, String key) async {
  final finder = _byKey(key);
  await _waitUntil(tester, () {
    final elements = finder.evaluate();
    if (elements.length != 1) return false;
    final widget = elements.single.widget;
    return widget is! ButtonStyleButton || widget.enabled;
  }, 'enabled $key');
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Finder _profileSummary(String key, String text) =>
    find.descendant(of: _byKey(key), matching: find.text(text));

Future<void> _enter(WidgetTester tester, String key, String text) async {
  final finder = _byKey(key);
  await tester.ensureVisible(finder);
  await tester.enterText(finder, text);
  FocusManager.instance.primaryFocus?.unfocus();
  await tester.pumpAndSettle();
}

Future<CompanionSnapshot> _readSaved() async {
  final path = await const MethodChannel(
    'anima/local_storage',
  ).invokeMethod<String>('databasePath');
  final store = await openLocalCompanion(path: path!);
  try {
    return await store.snapshot();
  } finally {
    store.dispose();
  }
}

Future<void> _closeApp(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox.shrink());
  await tester.pumpAndSettle();
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('Android M1: offline setup, profiles, care and SQLite reopen', (
    tester,
  ) async {
    await tester.pumpWidget(const AnimaApp());
    await _waitFor(tester, _byKey('setup-continue'));
    final initial = await _readSaved();
    expect(initial.setupCompleted, isFalse);
    expect(_byKey('main-conversation'), findsNothing);
    await _tap(tester, 'setup-continue');
    await _tap(tester, 'setup-edit-role');
    await _enter(tester, 'role-display-name', '　');
    await _tap(tester, 'role-save');
    await _waitFor(tester, find.text('请输入角色名称'));
    expect((await _readSaved()).role, initial.role);
    await _enter(tester, 'role-display-name', '窗台小芽');
    await _tap(tester, 'role-save');
    final savedRole = _byKey('setup-role-name');
    await _waitUntil(
      tester,
      () =>
          savedRole.evaluate().length == 1 &&
          tester.widget<Text>(savedRole).data == '窗台小芽',
      'saved role in setup',
    );
    await tester.pumpAndSettle();
    await _closeApp(tester);

    await tester.pumpWidget(const AnimaApp());
    await _waitFor(tester, _byKey('setup-continue'));
    expect(_byKey('main-conversation'), findsNothing);
    await _tap(tester, 'setup-continue');
    expect(tester.widget<Text>(_byKey('setup-role-name')).data, '窗台小芽');
    await _tap(tester, 'setup-skip-model');
    await tester.tap(find.byTooltip('返回上一步'));
    await tester.pumpAndSettle();
    expect(tester.widget<Text>(_byKey('setup-role-name')).data, '窗台小芽');
    await _tap(tester, 'setup-skip-model');
    await _tap(tester, 'setup-complete');
    await _waitFor(tester, _byKey('main-conversation'));
    await tester.pumpAndSettle();
    expect(_byKey('setup-continue'), findsNothing);
    expect(find.text('还没有聊天记录。'), findsOneWidget);
    await _tap(tester, 'open-model-settings');
    expect(find.text('模型'), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();

    await _tap(tester, 'open-profiles');
    await _tap(tester, 'open-world-blueprint');
    await _enter(tester, 'world-world-name', '江畔书肆');
    await _tap(tester, 'world-era-mode');
    final ancient = find.text('古风架空');
    await tester.ensureVisible(ancient);
    await tester.pumpAndSettle();
    await tester.tap(ancient);
    await tester.pumpAndSettle();
    await _tap(tester, 'world-save');
    await _waitFor(
      tester,
      _profileSummary('open-world-blueprint', '江畔书肆 · 古风架空'),
    );
    await _tap(tester, 'open-user-profile');
    await _enter(tester, 'user-preferred-name', '阿禾');
    await _tap(tester, 'user-save');
    await _waitFor(tester, _profileSummary('open-user-profile', '阿禾'));
    await tester.pageBack();
    await tester.pumpAndSettle();

    await _tap(tester, 'open-care');
    await _tap(tester, 'care-feed');
    await _waitFor(tester, find.text('最近变化：已喂食。'));
    expect(tester.widget<Text>(_byKey('care-satiety')).data, '饱腹度 90/100');
    await _tap(tester, 'care-rest');
    await _waitFor(tester, find.text('模拟状态 · 休息中'));
    await _tap(tester, 'care-pause');
    await _waitFor(tester, find.text('模拟状态 · 已暂停'));
    expect(tester.widget<FilledButton>(_byKey('care-feed')).onPressed, isNull);
    final saved = await _readSaved();
    expect(saved.setupCompleted, isTrue);
    expect(saved.roleId, initial.roleId);
    expect(saved.conversationId, initial.conversationId);
    expect(saved.world.eraMode, EraMode.ancient);
    expect(saved.user.preferredName, '阿禾');
    expect(saved.state.resting && saved.state.paused, isTrue);
    await _closeApp(tester);

    await tester.pumpWidget(const AnimaApp());
    await _waitFor(tester, _byKey('main-conversation'));
    await tester.pumpAndSettle();
    expect(_byKey('setup-continue'), findsNothing);
    expect(tester.widget<Text>(_byKey('companion-name')).data, '窗台小芽');
    final reopened = await _readSaved();
    expect(reopened.conversationId, saved.conversationId);
    expect(reopened.role, saved.role);
    expect(reopened.world, saved.world);
    expect(reopened.user, saved.user);
    expect(reopened.state, saved.state);
    expect(reopened.history.messages, isEmpty);

    await _tap(tester, 'open-profiles');
    await _tap(tester, 'open-role-profile');
    await _tap(tester, 'role-reset');
    await _tap(tester, 'role-confirm-reset');
    await _waitFor(
      tester,
      _profileSummary('open-role-profile', initial.role.displayName),
    );
    final restored = await _readSaved();
    expect(restored.role.displayName, initial.role.displayName);
    expect(restored.role.revision, saved.role.revision + 1);
    expect(restored.world, saved.world);
    expect(restored.user, saved.user);
    expect(restored.state, saved.state);
    expect(restored.conversationId, saved.conversationId);
    expect(restored.setupCompleted, isTrue);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await _tap(tester, 'open-care');
    await _tap(tester, 'care-pause');
    await _waitFor(tester, find.text('模拟状态 · 休息中'));
    await _tap(tester, 'care-rest');
    await _waitFor(tester, find.text('模拟状态 · 活动中'));
    debugPrint(
      'M1 offline companion passed: setup gate, profile validation and care persisted across reopening SQLite.',
    );
  });
}
