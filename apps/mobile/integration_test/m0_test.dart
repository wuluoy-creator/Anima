import 'package:anima/main.dart' as app;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

Finder byKey(String key) => find.byKey(Key(key));

Future<void> waitFor(WidgetTester tester, bool Function() ready) async {
  final elapsed = Stopwatch()..start();
  while (!ready()) {
    if (elapsed.elapsed > const Duration(seconds: 12)) {
      fail('Timed out waiting for the native probe');
    }
    await Future<void>.delayed(const Duration(milliseconds: 30));
    await tester.pump();
  }
}

String text(WidgetTester tester, String key) =>
    tester.widget<Text>(byKey(key)).data!;

String selectable(WidgetTester tester, String key) =>
    tester.widget<SelectableText>(byKey(key)).data!;

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('Android M0: reconnect, stop and run native probes', (
    tester,
  ) async {
    await tester.pumpWidget(const app.AnimaApp(openDebugProbes: true));
    await waitFor(tester, () => byKey('open-reply').evaluate().isNotEmpty);
    await tester.tap(byKey('open-reply'));
    await tester.pumpAndSettle();

    bool hasStatus(String status) =>
        byKey('reply-status').evaluate().isNotEmpty &&
        text(tester, 'reply-status') == status;
    bool hasBody(String body) =>
        byKey('reply-body').evaluate().isNotEmpty &&
        selectable(tester, 'reply-body') == body;

    const firstParagraph = '这是一段';
    const completeText = '这是一段离线模拟回复。验证完成。';
    await tester.tap(byKey('start-reply'));
    await waitFor(tester, () => hasBody(firstParagraph));
    final firstRun = text(tester, 'run-id');
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(byKey('open-reply'));
    await tester.pumpAndSettle();
    await waitFor(tester, () => hasStatus('已完成'));
    expect(text(tester, 'run-id'), firstRun);
    expect(selectable(tester, 'reply-body'), completeText);
    final completeEvents = selectable(tester, 'reply-events').split('\n');
    expect(completeEvents.first, contains('snapshot'));
    expect(
      completeEvents.where((line) => line.contains('terminal completed')),
      hasLength(1),
    );
    debugPrint('$firstRun complete: ${completeEvents.join(', ')}');

    await tester.tap(byKey('start-reply'));
    await waitFor(tester, () => hasBody(firstParagraph));
    final stoppedRun = text(tester, 'run-id');
    expect(stoppedRun, isNot(firstRun));
    final stopLatency = Stopwatch()..start();
    await tester.tap(byKey('stop-reply'));
    await waitFor(tester, () => hasStatus('已停止（片段不完整）'));
    debugPrint(
      'Stop to visible terminal: ${stopLatency.elapsedMilliseconds} ms',
    );
    final stoppedEvents = selectable(tester, 'reply-events');
    await Future<void>.delayed(const Duration(seconds: 4));
    await tester.pump();
    expect(hasStatus('已停止（片段不完整）'), isTrue);
    expect(selectable(tester, 'reply-body'), firstParagraph);
    expect(selectable(tester, 'reply-events'), stoppedEvents);
    expect(
      stoppedEvents
          .split('\n')
          .where((line) => line.contains('terminal stopped')),
      hasLength(1),
    );
    debugPrint('$stoppedRun stopped: ${stoppedEvents.replaceAll('\n', ', ')}');

    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(byKey('open-reply'));
    await tester.pumpAndSettle();
    await waitFor(tester, () => hasStatus('已停止（片段不完整）'));
    expect(text(tester, 'run-id'), stoppedRun);
    expect(selectable(tester, 'reply-body'), firstParagraph);
    expect(selectable(tester, 'reply-events'), '2 snapshot stopped');

    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(byKey('open-native'));
    await tester.pumpAndSettle();
    await tester.tap(byKey('run-native'));
    await waitFor(tester, () => byKey('native-report').evaluate().isNotEmpty);
    final report = selectable(tester, 'native-report');
    debugPrint(report);
    const expectedPageSize = int.fromEnvironment('ANIMA_EXPECTED_PAGE_SIZE');
    if (expectedPageSize != 0) {
      expect(report, contains('Android 页面大小: $expectedPageSize B'));
    } else {
      expect(report, matches(RegExp(r'Android 页面大小: (4096|16384) B')));
    }
    expect(report, contains('实际命中: 窗台薄荷'));
    expect(report, contains('FTS5: 通过'));
    expect(report, contains('JS 样本: 通过'));
    expect(report, contains('JS 超时: 通过 (js_timeout)'));
    expect(report, contains('JS 内存: 通过 (js_memory_limit)'));
    expect(report, contains('JS 后续调用: 通过'));

    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(byKey('open-model-verification'));
    await tester.pumpAndSettle();
    final verify = byKey('verify-model');
    await tester.ensureVisible(verify);
    await tester.tap(verify);
    await tester.pump();
    expect(find.text('请输入 API 根地址'), findsOneWidget);
    expect(find.text('请输入 API Key'), findsOneWidget);
    expect(byKey('model-report'), findsNothing);

    await tester.ensureVisible(byKey('model-api-base'));
    await tester.enterText(byKey('model-api-base'), 'http://example.test/v1');
    await tester.ensureVisible(byKey('model-id'));
    await tester.enterText(byKey('model-id'), 'fixture-model');
    await tester.ensureVisible(byKey('model-api-key'));
    await tester.enterText(byKey('model-api-key'), 'fixture-token');
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    await tester.ensureVisible(verify);
    await tester.tap(verify);
    await waitFor(tester, () => byKey('model-report').evaluate().isNotEmpty);
    final modelReport = selectable(tester, 'model-report');
    expect(modelReport, contains('invalid_api_base'));
    expect(modelReport, isNot(contains('fixture-token')));
    await tester.ensureVisible(byKey('model-api-key'));
    expect(
      tester
          .widget<EditableText>(
            find.descendant(
              of: byKey('model-api-key'),
              matching: find.byType(EditableText),
            ),
          )
          .controller
          .text,
      isEmpty,
    );
  });
}
