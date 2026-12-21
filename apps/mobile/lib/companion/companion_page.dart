import 'dart:async';

import 'package:flutter/material.dart';

import '../src/rust/api/companion.dart';
import 'care_page.dart';
import 'profile_pages.dart';

class CompanionPage extends StatefulWidget {
  const CompanionPage({
    required this.store,
    required this.initial,
    this.debugProbes,
    super.key,
  });

  final LocalCompanion store;
  final CompanionSnapshot initial;
  final WidgetBuilder? debugProbes;

  @override
  State<CompanionPage> createState() => _CompanionPageState();
}

class _CompanionPageState extends State<CompanionPage> {
  late CompanionSnapshot _data = widget.initial;
  late bool _hasOlder = widget.initial.history.hasOlder;
  late final AppLifecycleListener _lifecycle;
  final _older = <LocalMessage>[];
  bool _loadingOlder = false;
  int _refreshId = 0;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onResume: () => unawaited(_refresh()));
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  Future<void> _refresh() async {
    final id = ++_refreshId;
    try {
      final data = await widget.store.snapshot();
      if (mounted && id == _refreshId) setState(() => _data = data);
    } catch (_) {
      if (mounted && id == _refreshId) _readError();
    }
  }

  void _readError() => ScaffoldMessenger.of(
    context,
  ).showSnackBar(const SnackBar(content: Text('无法读取本机数据，请稍后重试。')));

  Future<void> _open(Widget page) async {
    await Navigator.of(
      context,
    ).push<void>(MaterialPageRoute(builder: (_) => page));
    if (mounted) await _refresh();
  }

  Future<void> _loadOlder(int beforeSeq) async {
    if (_loadingOlder) return;
    setState(() => _loadingOlder = true);
    try {
      final page = await widget.store.messagesBefore(beforeSeq: beforeSeq);
      if (!mounted) return;
      setState(() {
        _older.insertAll(0, page.messages);
        _hasOlder = page.hasOlder;
      });
    } catch (_) {
      if (mounted) _readError();
    } finally {
      if (mounted) setState(() => _loadingOlder = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final role = _data.role;
    final recent = _data.history.messages;
    void openSettings() => Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => _SettingsPage(debugProbes: widget.debugProbes),
      ),
    );

    return Scaffold(
      key: const Key('main-conversation'),
      appBar: AppBar(
        title: const Text('主会话'),
        actions: [
          IconButton(
            onPressed: openSettings,
            tooltip: '设置',
            icon: const Icon(Icons.settings_outlined),
          ),
        ],
      ),
      body: SafeArea(
        top: false,
        child: CustomScrollView(
          slivers: [
            SliverPadding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 12),
              sliver: SliverToBoxAdapter(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Card(
                      child: Padding(
                        padding: const EdgeInsets.all(16),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            CircleAvatar(
                              child: Icon(roleAvatarIcon(role.avatarRef)),
                            ),
                            const SizedBox(height: 8),
                            Text(
                              role.displayName,
                              key: const Key('companion-name'),
                              style: Theme.of(context).textTheme.headlineSmall,
                            ),
                            const SizedBox(height: 8),
                            RoleStateSummary(state: _data.state),
                            const SizedBox(height: 12),
                            Wrap(
                              spacing: 8,
                              runSpacing: 8,
                              children: [
                                OutlinedButton(
                                  key: const Key('open-care'),
                                  onPressed: () => _open(
                                    CarePage(
                                      store: widget.store,
                                      initial: _data.state,
                                    ),
                                  ),
                                  child: const Text('养成'),
                                ),
                                OutlinedButton(
                                  key: const Key('open-profiles'),
                                  onPressed: () => _open(
                                    ProfilesPage(
                                      store: widget.store,
                                      role: role,
                                      world: _data.world,
                                      user: _data.user,
                                    ),
                                  ),
                                  child: const Text('档案设定'),
                                ),
                              ],
                            ),
                          ],
                        ),
                      ),
                    ),
                    const SizedBox(height: 16),
                    Text('聊天记录', style: Theme.of(context).textTheme.titleLarge),
                    if (recent.isEmpty) ...[
                      const SizedBox(height: 8),
                      const Text('还没有聊天记录。'),
                    ],
                    if (_hasOlder)
                      TextButton(
                        key: const Key('load-older-messages'),
                        onPressed: _loadingOlder
                            ? null
                            : () => _loadOlder(
                                (_older.isEmpty ? recent.first : _older.first)
                                    .seq,
                              ),
                        child: Text(_loadingOlder ? '正在读取…' : '查看更早的消息'),
                      ),
                  ],
                ),
              ),
            ),
            SliverPadding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              sliver: SliverList.builder(
                itemCount: _older.length + recent.length,
                itemBuilder: (_, index) {
                  final message = index < _older.length
                      ? _older[index]
                      : recent[index - _older.length];
                  return Card(
                    key: ValueKey(message.seq),
                    child: Padding(
                      padding: const EdgeInsets.all(12),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            message.speaker == 'user' ? '你' : role.displayName,
                          ),
                          if (message.status != 'completed') const Text('不完整'),
                          SelectableText(message.text),
                        ],
                      ),
                    ),
                  );
                },
              ),
            ),
            SliverPadding(
              padding: const EdgeInsets.fromLTRB(16, 8, 16, 16),
              sliver: SliverToBoxAdapter(
                child: Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: Card(
                    child: Padding(
                      padding: const EdgeInsets.all(16),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          const Text('尚未配置模型，不会自动生成回复。'),
                          TextButton(
                            key: const Key('open-model-settings'),
                            onPressed: openSettings,
                            child: const Text('前往设置 → 模型'),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _SettingsPage extends StatelessWidget {
  const _SettingsPage({this.debugProbes});

  final WidgetBuilder? debugProbes;

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('设置')),
    body: SafeArea(
      top: false,
      child: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          Text('模型', style: Theme.of(context).textTheme.titleLarge),
          const SizedBox(height: 8),
          const Card(
            child: Padding(
              padding: EdgeInsets.all(16),
              child: Text('模型未配置。你仍然可以离线查阅聊天记录、编辑档案和养成。'),
            ),
          ),
          if (debugProbes case final open?)
            ListTile(
              title: const Text('技术验证'),
              subtitle: const Text('调试探针与一次性模型验证'),
              trailing: const Icon(Icons.chevron_right),
              onTap: () => Navigator.of(
                context,
              ).push<void>(MaterialPageRoute(builder: open)),
            ),
        ],
      ),
    ),
  );
}
