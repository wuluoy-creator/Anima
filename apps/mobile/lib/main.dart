import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'companion/companion_page.dart';
import 'companion/setup_page.dart';
import 'model_verification_page.dart';
import 'src/rust/api.dart' as rust;
import 'src/rust/api/companion.dart';
import 'src/rust/frb_generated.dart';

void main() => runApp(const AnimaApp());

Future<void>? _coreReady;
const _storage = MethodChannel('anima/local_storage');

class AnimaApp extends StatefulWidget {
  const AnimaApp({super.key, this.openDebugProbes = false});

  final bool openDebugProbes;

  @override
  State<AnimaApp> createState() => _AnimaAppState();
}

class _AnimaAppState extends State<AnimaApp> {
  static const _seed = Color(0xff435f61);
  late var _startup = _open();
  LocalCompanion? _store;
  CompanionSnapshot? _completed;

  Future<CompanionSnapshot?> _open() async {
    try {
      await (_coreReady ??= RustLib.init());
    } catch (_) {
      _coreReady = null;
      rethrow;
    }
    if (kDebugMode && widget.openDebugProbes) return null;
    final path = await _storage.invokeMethod<String>('databasePath');
    if (path == null) throw StateError('missing_database_path');
    final store = await openLocalCompanion(path: path);
    try {
      final data = await store.snapshot();
      if (mounted) {
        _store = store;
      } else {
        store.dispose();
      }
      return data;
    } catch (_) {
      store.dispose();
      rethrow;
    }
  }

  @override
  void dispose() {
    _store?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Anima',
    theme: ThemeData(colorSchemeSeed: _seed),
    darkTheme: ThemeData(colorSchemeSeed: _seed, brightness: Brightness.dark),
    home: FutureBuilder<CompanionSnapshot?>(
      future: _startup,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Scaffold(
            body: Center(
              child: CircularProgressIndicator(semanticsLabel: '正在打开 Anima'),
            ),
          );
        }
        if (snapshot.hasError) {
          return Scaffold(
            appBar: AppBar(title: const Text('Anima')),
            body: ListView(
              padding: const EdgeInsets.all(20),
              children: [
                const Text('无法打开本机数据。请检查设备存储空间，或重新启动 Anima。'),
                const SizedBox(height: 12),
                OutlinedButton(
                  onPressed: () => setState(() => _startup = _open()),
                  child: const Text('重试'),
                ),
              ],
            ),
          );
        }
        if (kDebugMode && widget.openDebugProbes) {
          return const _DebugProbePage();
        }
        final data = _completed ?? snapshot.requireData!;
        final store = _store!;
        if (!data.setupCompleted) {
          return SetupPage(
            store: store,
            initialRole: data.role,
            onComplete: (saved) => setState(() => _completed = saved),
          );
        }
        return CompanionPage(
          store: store,
          initial: data,
          debugProbes: kDebugMode ? (_) => const _DebugProbePage() : null,
        );
      },
    ),
  );
}

class _DebugProbePage extends StatelessWidget {
  const _DebugProbePage();

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Anima 技术验证')),
    body: ListView(
      padding: const EdgeInsets.all(20),
      children: [
        Text(
          'Android 技术验证 · M0',
          style: Theme.of(context).textTheme.headlineSmall,
        ),
        const SizedBox(height: 8),
        const Text('流式验证和原生探针可离线使用。'),
        const SizedBox(height: 20),
        FilledButton(
          key: const Key('open-reply'),
          onPressed: () => Navigator.of(context).push<void>(
            MaterialPageRoute(builder: (_) => const _ReplyProbePage()),
          ),
          child: const Text('打开流式验证'),
        ),
        OutlinedButton(
          key: const Key('open-native'),
          onPressed: () => Navigator.of(context).push<void>(
            MaterialPageRoute(builder: (_) => const _NativeProbePage()),
          ),
          child: const Text('打开原生探针'),
        ),
        if (kDebugMode)
          OutlinedButton(
            key: const Key('open-model-verification'),
            onPressed: () => Navigator.of(context).push<void>(
              MaterialPageRoute(builder: (_) => const ModelVerificationPage()),
            ),
            child: const Text('验证模型接口'),
          ),
      ],
    ),
  );
}

class _ReplyProbePage extends StatefulWidget {
  const _ReplyProbePage();

  @override
  State<_ReplyProbePage> createState() => _ReplyProbePageState();
}

class _ReplyProbePageState extends State<_ReplyProbePage> {
  StreamSubscription<rust.ReplyUpdate>? _subscription;
  int _watchGeneration = 0;
  int? _runId;
  int? _seq;
  rust.ReplyPhase? _phase;
  String _body = '';
  final _events = <String>[];
  bool _busy = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    unawaited(
      _command(() async {
        final id = await rust.currentFakeRunId();
        if (mounted && id != null) _watch(id);
      }),
    );
  }

  @override
  void dispose() {
    unawaited(_subscription?.cancel());
    super.dispose();
  }

  Future<void> _command(Future<void> Function() action) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } catch (_) {
      if (mounted) setState(() => _error = '原生命令执行失败。');
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _start() => _command(() async {
    final id = await rust.startFakeReply();
    if (!mounted) return;
    if (id == null) {
      setState(() => _error = '已有模拟回复在运行。');
      return;
    }
    _watch(id);
  });

  Future<void> _stop(int id) => _command(() async {
    await rust.stopFakeReply(runId: id);
  });

  void _watch(int id) {
    final generation = ++_watchGeneration;
    unawaited(_subscription?.cancel());
    setState(() {
      if (_runId != id) {
        _runId = id;
        _phase = null;
        _body = '';
        _events.clear();
      }
      _seq = null;
    });
    _subscription = rust
        .watchFakeReply(runId: id)
        .listen(
          (event) {
            if (!mounted ||
                generation != _watchGeneration ||
                event.runId != id) {
              return;
            }
            if (event.kind != rust.ReplyUpdateKind.snapshot) {
              final seq = _seq;
              if (seq != null && event.seq <= seq) return;
              if (seq == null || event.seq != seq + 1) {
                _watch(id);
                return;
              }
            }
            setState(() {
              _seq = event.seq;
              _phase = event.phase;
              switch (event.kind) {
                case rust.ReplyUpdateKind.snapshot:
                  _body = event.text;
                case rust.ReplyUpdateKind.delta:
                  _body += event.text;
                case rust.ReplyUpdateKind.terminal:
                  break;
              }
              _events.add(
                '${event.seq} ${event.kind.name} ${event.phase.name}',
              );
            });
          },
          onError: (Object _) {
            if (mounted && generation == _watchGeneration) {
              setState(() => _error = '无法读取原生事件流。');
            }
          },
        );
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('离线流式验证')),
    body: ListView(
      padding: const EdgeInsets.all(20),
      children: [
        const Text('返回首页不会停止当前运行；重新进入会从 Rust 读取快照。'),
        const SizedBox(height: 12),
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: [
            FilledButton(
              key: const Key('start-reply'),
              onPressed:
                  _busy ||
                      (_runId != null &&
                          (_phase == null || _phase == rust.ReplyPhase.running))
                  ? null
                  : _start,
              child: const Text('开始模拟回复'),
            ),
            OutlinedButton(
              key: const Key('stop-reply'),
              onPressed: !_busy && _phase == rust.ReplyPhase.running
                  ? () => _stop(_runId!)
                  : null,
              child: const Text('停止'),
            ),
          ],
        ),
        if (_error case final error?) Text(error),
        if (_runId case final id?) ...[
          const SizedBox(height: 16),
          Text('run_id: $id', key: const Key('run-id')),
          Text(switch (_phase) {
            null => '正在订阅',
            rust.ReplyPhase.running => '运行中',
            rust.ReplyPhase.completed => '已完成',
            rust.ReplyPhase.stopped => '已停止（片段不完整）',
          }, key: const Key('reply-status')),
          const SizedBox(height: 8),
          SelectableText(_body, key: const Key('reply-body')),
          const SizedBox(height: 16),
          const Text('事件序号 · 类型 · 状态'),
          SelectableText(_events.join('\n'), key: const Key('reply-events')),
        ],
      ],
    ),
  );
}

class _NativeProbePage extends StatefulWidget {
  const _NativeProbePage();

  @override
  State<_NativeProbePage> createState() => _NativeProbePageState();
}

class _NativeProbePageState extends State<_NativeProbePage> {
  static const _expectedMarkdown = '- [ ] 准备议程\n- [x] 确认时间\n';
  bool _running = false;
  String? _report;

  Future<void> _runProbes() async {
    setState(() => _running = true);
    String report;
    try {
      final pageSize = await rust.nativePageSize();
      final fts = await rust.checkFts5();
      final sample = await rust.checkJs(testCase: rust.JsCase.sample);
      final timeout = await rust.checkJs(testCase: rust.JsCase.timeout);
      final memory = await rust.checkJs(testCase: rust.JsCase.memory);
      final recovered = await rust.checkJs(testCase: rust.JsCase.sample);
      report = [
        'Android 页面大小: ${pageSize ?? '未知'} B',
        if (fts != null) ...[
          'SQLite ${fts.sqliteVersion} · FTS5',
          '预期来源: ${fts.expected.join('、')}',
          '实际命中: ${fts.matched.join('、')}',
          'FTS5: ${_result(fts.matched.length == 1 && fts.matched.single == '窗台薄荷')}',
        ] else
          'FTS5: 调用失败',
        'JS 样本: ${_result(sample.markdown == _expectedMarkdown)}',
        if (sample.markdown case final markdown?) markdown.trimRight(),
        'JS 超时: ${_result(timeout.failureCode == 'js_timeout')} (${timeout.failureCode ?? '无原因码'})',
        'JS 内存: ${_result(memory.failureCode == 'js_memory_limit')} (${memory.failureCode ?? '无原因码'})',
        'JS 后续调用: ${_result(recovered.markdown == _expectedMarkdown)}',
      ].join('\n');
    } catch (_) {
      report = '无法完成原生探针。';
    }
    if (!mounted) return;
    setState(() {
      _running = false;
      _report = report;
    });
  }

  String _result(bool passed) => passed ? '通过' : '失败';

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('原生探针')),
    body: ListView(
      padding: const EdgeInsets.all(20),
      children: [
        const Text('验证包内 SQLite、随包 JavaScript 和当前进程的页面大小。'),
        const SizedBox(height: 12),
        FilledButton(
          key: const Key('run-native'),
          onPressed: _running ? null : _runProbes,
          child: Text(_running ? '正在验证…' : '运行原生探针'),
        ),
        const SizedBox(height: 16),
        if (_report case final report?)
          SelectableText(report, key: const Key('native-report')),
      ],
    ),
  );
}
