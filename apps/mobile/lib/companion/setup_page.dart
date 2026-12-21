import 'package:flutter/material.dart';

import '../src/rust/api/companion.dart';
import 'profile_pages.dart';

class SetupPage extends StatefulWidget {
  const SetupPage({
    required this.store,
    required this.initialRole,
    required this.onComplete,
    super.key,
  });

  final LocalCompanion store;
  final RoleProfile initialRole;
  final ValueChanged<CompanionSnapshot> onComplete;

  @override
  State<SetupPage> createState() => _SetupPageState();
}

class _SetupPageState extends State<SetupPage> {
  late RoleProfile _role = widget.initialRole;
  int _step = 0;
  bool _saving = false;
  bool _error = false;

  void _back() => setState(() {
    _step--;
    _error = false;
  });

  Future<void> _editRole() async {
    final saved = await Navigator.of(context).push<RoleProfile>(
      MaterialPageRoute(
        builder: (_) => RoleProfilePage(store: widget.store, initial: _role),
      ),
    );
    if (mounted && saved != null) setState(() => _role = saved);
  }

  Future<void> _complete() async {
    setState(() {
      _saving = true;
      _error = false;
    });
    try {
      final saved = await widget.store.completeSetup();
      if (mounted) widget.onComplete(saved);
    } catch (_) {
      if (mounted) {
        setState(() {
          _saving = false;
          _error = true;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: _step == 0,
    onPopInvokedWithResult: (didPop, _) {
      if (!didPop && _step > 0 && !_saving) _back();
    },
    child: Scaffold(
      appBar: AppBar(
        title: const Text('Anima · 首次设置'),
        leading: _step > 0
            ? IconButton(
                tooltip: '返回上一步',
                onPressed: _saving ? null : _back,
                icon: const BackButtonIcon(),
              )
            : null,
      ),
      body: SafeArea(
        top: false,
        child: SingleChildScrollView(
          key: ValueKey(_step),
          padding: const EdgeInsets.all(20),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text('第 ${_step + 1} 步，共 3 步'),
              const SizedBox(height: 8),
              Text(switch (_step) {
                0 => '欢迎使用 Anima',
                1 => '基础设置',
                _ => '准备进入陪伴',
              }, style: Theme.of(context).textTheme.headlineSmall),
              const SizedBox(height: 16),
              if (_step == 0) ...[
                const Text('Anima 有一位默认陪伴角色。你可以照料它、设定它的世界；任务委托与日常聊天分开。'),
                const SizedBox(height: 12),
                const Text('档案、聊天和养成数据保存在本机，不需要注册或授予系统权限。离线时也能编辑档案、查看聊天和养成。'),
                const SizedBox(height: 12),
                const Text('配置并使用联网模型后，请求会发往你选择的模型服务。本次引导不会联网，也不授权发送任何资料。'),
                const SizedBox(height: 24),
                FilledButton(
                  key: const Key('setup-continue'),
                  onPressed: () => setState(() => _step = 1),
                  child: const Text('继续'),
                ),
              ] else if (_step == 1) ...[
                Card(
                  child: ListTile(
                    leading: CircleAvatar(
                      child: Icon(roleAvatarIcon(_role.avatarRef)),
                    ),
                    title: Text(
                      _role.displayName,
                      key: const Key('setup-role-name'),
                    ),
                    subtitle: const Text('可沿用当前角色。世界蓝图与用户档案可以稍后填写。'),
                  ),
                ),
                OutlinedButton(
                  key: const Key('setup-edit-role'),
                  onPressed: _editRole,
                  child: const Text('编辑角色档案'),
                ),
                const SizedBox(height: 12),
                const Text('模型尚未配置。你可以先使用离线陪伴功能。'),
                const SizedBox(height: 12),
                FilledButton(
                  key: const Key('setup-skip-model'),
                  onPressed: () => setState(() => _step = 2),
                  child: const Text('稍后配置'),
                ),
              ] else ...[
                Text('将进入与 ${_role.displayName} 的主会话。不配置模型也可以查看本机数据和进行养成。'),
                const SizedBox(height: 16),
                if (_error)
                  Semantics(
                    liveRegion: true,
                    child: const Text('无法保存首次设置，请重试。'),
                  ),
                FilledButton(
                  key: const Key('setup-complete'),
                  onPressed: _saving ? null : _complete,
                  child: Text(_saving ? '正在保存…' : '完成并进入陪伴'),
                ),
              ],
            ],
          ),
        ),
      ),
    ),
  );
}
