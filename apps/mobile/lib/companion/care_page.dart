import 'dart:async';
import 'dart:math';

import 'package:flutter/material.dart';

import '../src/rust/api/companion.dart';

class RoleStateSummary extends StatelessWidget {
  const RoleStateSummary({required this.state, super.key});

  final RoleState state;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        '模拟状态 · ${state.paused
            ? '已暂停'
            : state.resting
            ? '休息中'
            : '活动中'}',
        key: const Key('care-mode'),
        style: Theme.of(context).textTheme.titleMedium,
      ),
      const SizedBox(height: 8),
      Wrap(
        spacing: 16,
        runSpacing: 4,
        children: [
          Text('心情 ${state.mood}/100', key: const Key('care-mood')),
          Text('精力 ${state.energy}/100', key: const Key('care-energy')),
          Text('饱腹度 ${state.satiety}/100', key: const Key('care-satiety')),
        ],
      ),
      const SizedBox(height: 8),
      Text(switch (state.lastChange) {
        'fed' => '最近变化：已喂食。',
        'rest_started' => '最近变化：开始休息，精力会随时间恢复。',
        'rest_ended' => '最近变化：结束休息。',
        'paused' => '最近变化：模拟已暂停。',
        'resumed' => '最近变化：从当前状态继续，不补算暂停时间。',
        'rest_elapsed' => '最近变化：已按休息时长更新状态。',
        'time_elapsed' => '最近变化：已按经过的时间更新状态。',
        _ => '最近变化：初始状态。',
      }, key: const Key('care-reason')),
    ],
  );
}

class CarePage extends StatefulWidget {
  const CarePage({required this.store, required this.initial, super.key});

  final LocalCompanion store;
  final RoleState initial;

  @override
  State<CarePage> createState() => _CarePageState();
}

class _CarePageState extends State<CarePage> {
  late RoleState _state = widget.initial;
  late final AppLifecycleListener _lifecycle;
  bool _busy = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onResume: () => unawaited(_refresh()));
    unawaited(_refresh());
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  Future<void> _refresh() => _update(
    () async => (await widget.store.snapshot()).state,
    '无法读取模拟状态，请稍后重试。',
  );

  Future<void> _care(CareAction action) => _update(() {
    final random = Random.secure();
    final id = List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    return widget.store.recordCare(eventId: id, action: action);
  }, '无法保存这次操作，请稍后重试。');

  Future<void> _update(
    Future<RoleState> Function() perform,
    String error,
  ) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final result = await perform();
      if (mounted) setState(() => _state = result);
    } catch (_) {
      if (mounted) setState(() => _error = error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('养成')),
    body: SafeArea(
      top: false,
      child: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: RoleStateSummary(state: _state),
            ),
          ),
          const SizedBox(height: 12),
          const Text('这些指标只用于虚拟角色，不读取设备健康数据。'),
          const SizedBox(height: 12),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              FilledButton(
                key: const Key('care-feed'),
                onPressed: _busy || _state.paused
                    ? null
                    : () => _care(CareAction.feed),
                child: const Text('喂食'),
              ),
              OutlinedButton(
                key: const Key('care-rest'),
                onPressed: _busy || _state.paused
                    ? null
                    : () => _care(
                        _state.resting
                            ? CareAction.endRest
                            : CareAction.startRest,
                      ),
                child: Text(_state.resting ? '结束休息' : '开始休息'),
              ),
              OutlinedButton(
                key: const Key('care-pause'),
                onPressed: _busy
                    ? null
                    : () => _care(
                        _state.paused ? CareAction.resume : CareAction.pause,
                      ),
                child: Text(_state.paused ? '恢复模拟' : '暂停模拟'),
              ),
            ],
          ),
          if (_error case final message?) ...[
            const SizedBox(height: 12),
            Semantics(
              liveRegion: true,
              child: Text(
                message,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ),
          ],
        ],
      ),
    ),
  );
}
