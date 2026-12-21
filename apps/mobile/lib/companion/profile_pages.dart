import 'package:flutter/material.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge.dart';

import '../src/rust/api/companion.dart';

const _eraLabels = <EraMode?, String>{
  null: '不设置',
  EraMode.modern: '现代日常',
  EraMode.ancient: '古风架空',
  EraMode.fantasy: '奇幻',
  EraMode.custom: '自定义',
};

IconData roleAvatarIcon(RoleAvatar avatar) => switch (avatar) {
  RoleAvatar.sprout => Icons.eco_outlined,
  RoleAvatar.moon => Icons.dark_mode_outlined,
  RoleAvatar.star => Icons.star_border,
};

class RoleProfilePage extends StatelessWidget {
  const RoleProfilePage({
    required this.store,
    required this.initial,
    super.key,
  });

  final LocalCompanion store;
  final RoleProfile initial;

  @override
  Widget build(BuildContext context) => _ProfileEditor<RoleProfile, RoleAvatar>(
    id: 'role',
    title: '角色档案',
    description: '设定角色是谁，以及它平时怎样说话和相处。',
    fields: [
      _TextDraft(
        'display_name',
        '角色名称（必填）',
        initial.displayName,
        singleLine: true,
      ),
      _TextDraft('identity', '身份与来历', initial.identity),
      _TextDraft('appearance', '外观', initial.appearance),
      _TextDraft('personality', '性格与动机', initial.personality),
      _TextDraft('habits', '日常习惯', initial.habits),
      _TextDraft('voice', '说话风格与口吻示例', initial.voice),
      _TextDraft('boundaries', '互动边界', initial.boundaries),
    ],
    choice: (
      id: 'avatar_ref',
      label: '头像',
      initial: initial.avatarRef,
      items: [
        for (final avatar in RoleAvatar.values)
          DropdownMenuItem(
            value: avatar,
            child: Row(
              children: [
                Icon(roleAvatarIcon(avatar), size: 20),
                const SizedBox(width: 8),
                Flexible(
                  child: Text(switch (avatar) {
                    RoleAvatar.sprout => '嫩芽',
                    RoleAvatar.moon => '月亮',
                    RoleAvatar.star => '星星',
                  }, overflow: TextOverflow.ellipsis),
                ),
              ],
            ),
          ),
      ],
    ),
    save: (draft, avatar) => store.saveRoleProfile(
      profile: RoleProfile(
        displayName: draft['display_name']!,
        avatarRef: avatar!,
        identity: draft['identity']!,
        appearance: draft['appearance']!,
        personality: draft['personality']!,
        habits: draft['habits']!,
        voice: draft['voice']!,
        boundaries: draft['boundaries']!,
        revision: initial.revision,
      ),
    ),
    reset: (
      id: 'reset',
      label: '恢复默认',
      prompt: '恢复默认角色档案？',
      execute: store.resetRoleProfile,
    ),
  );
}

class ProfilesPage extends StatefulWidget {
  const ProfilesPage({
    required this.store,
    required this.role,
    required this.world,
    required this.user,
    super.key,
  });

  final LocalCompanion store;
  final RoleProfile role;
  final WorldBlueprint world;
  final UserProfile user;

  @override
  State<ProfilesPage> createState() => _ProfilesPageState();
}

class _ProfilesPageState extends State<ProfilesPage> {
  late RoleProfile _role = widget.role;
  late WorldBlueprint _world = widget.world;
  late UserProfile _user = widget.user;

  Future<void> _edit<T extends Object>(
    Widget page,
    ValueChanged<T> apply,
  ) async {
    final saved = await Navigator.of(
      context,
    ).push<T>(MaterialPageRoute<T>(builder: (_) => page));
    if (mounted && saved != null) setState(() => apply(saved));
  }

  String _filled(Iterable<String> values) =>
      values.any((value) => value.isNotEmpty) ? '已填写' : '未填写';

  String get _worldSummary {
    final headings = [
      if (_world.worldName.isNotEmpty) _world.worldName,
      if (_world.eraMode case final era?) _eraLabels[era]!,
    ];
    return headings.isNotEmpty
        ? headings.join(' · ')
        : _filled([
            _world.background,
            _world.tone,
            _world.rules,
            _world.scenes,
            _world.relationships,
          ]);
  }

  String get _userSummary => _user.preferredName.isNotEmpty
      ? _user.preferredName
      : _filled([
          _user.bio,
          _user.relationship,
          _user.communication,
          _user.topics,
        ]);

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('档案')),
    body: SafeArea(
      top: false,
      child: ListView(
        padding: const EdgeInsets.all(20),
        children: [
          ListTile(
            key: const Key('open-role-profile'),
            leading: CircleAvatar(child: Icon(roleAvatarIcon(_role.avatarRef))),
            title: const Text('角色档案'),
            subtitle: Text(_role.displayName, overflow: TextOverflow.ellipsis),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => _edit<RoleProfile>(
              RoleProfilePage(store: widget.store, initial: _role),
              (saved) => _role = saved,
            ),
          ),
          ListTile(
            key: const Key('open-world-blueprint'),
            title: const Text('世界蓝图'),
            subtitle: Text(_worldSummary, overflow: TextOverflow.ellipsis),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => _edit<WorldBlueprint>(
              _WorldBlueprintPage(store: widget.store, initial: _world),
              (saved) => _world = saved,
            ),
          ),
          ListTile(
            key: const Key('open-user-profile'),
            title: const Text('用户档案'),
            subtitle: Text(_userSummary, overflow: TextOverflow.ellipsis),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => _edit<UserProfile>(
              _UserProfilePage(store: widget.store, initial: _user),
              (saved) => _user = saved,
            ),
          ),
        ],
      ),
    ),
  );
}

class _WorldBlueprintPage extends StatelessWidget {
  const _WorldBlueprintPage({required this.store, required this.initial});

  final LocalCompanion store;
  final WorldBlueprint initial;

  @override
  Widget build(BuildContext context) => _ProfileEditor<WorldBlueprint, EraMode>(
    id: 'world',
    title: '世界蓝图',
    description: '设定虚构世界的背景与规则，可全部留空。',
    fields: [
      _TextDraft('world_name', '世界名称', initial.worldName, singleLine: true),
      _TextDraft('background', '背景', initial.background),
      _TextDraft('tone', '基调', initial.tone),
      _TextDraft('rules', '特殊规则', initial.rules),
      _TextDraft('scenes', '常见场景', initial.scenes),
      _TextDraft('relationships', '虚构人物与关系摘要', initial.relationships),
    ],
    choice: (
      id: 'era_mode',
      label: '时代模式',
      initial: initial.eraMode,
      items: [
        for (final entry in _eraLabels.entries)
          DropdownMenuItem(value: entry.key, child: Text(entry.value)),
      ],
    ),
    save: (draft, era) => store.saveWorldBlueprint(
      profile: WorldBlueprint(
        worldName: draft['world_name']!,
        eraMode: era,
        background: draft['background']!,
        tone: draft['tone']!,
        rules: draft['rules']!,
        scenes: draft['scenes']!,
        relationships: draft['relationships']!,
        revision: initial.revision,
      ),
    ),
    reset: (
      id: 'clear',
      label: '清空世界蓝图',
      prompt: '清空世界蓝图？',
      execute: () => store.saveWorldBlueprint(
        profile: WorldBlueprint(
          worldName: '',
          eraMode: null,
          background: '',
          tone: '',
          rules: '',
          scenes: '',
          relationships: '',
          revision: initial.revision,
        ),
      ),
    ),
  );
}

class _UserProfilePage extends StatelessWidget {
  const _UserProfilePage({required this.store, required this.initial});

  final LocalCompanion store;
  final UserProfile initial;

  @override
  Widget build(BuildContext context) => _ProfileEditor<UserProfile, Never>(
    id: 'user',
    title: '用户档案',
    description: '这些资料由你填写，全部选填，保存在本机。',
    fields: [
      _TextDraft(
        'preferred_name',
        '希望被怎样称呼',
        initial.preferredName,
        singleLine: true,
      ),
      _TextDraft('bio', '自我简介', initial.bio),
      _TextDraft('relationship', '与角色的关系', initial.relationship),
      _TextDraft('communication', '偏好的交流方式', initial.communication),
      _TextDraft('topics', '不想聊的话题', initial.topics),
    ],
    save: (draft, _) => store.saveUserProfile(
      profile: UserProfile(
        preferredName: draft['preferred_name']!,
        bio: draft['bio']!,
        relationship: draft['relationship']!,
        communication: draft['communication']!,
        topics: draft['topics']!,
        revision: initial.revision,
      ),
    ),
    reset: (
      id: 'clear',
      label: '清空用户档案',
      prompt: '清空用户档案？',
      execute: () => store.saveUserProfile(
        profile: UserProfile(
          preferredName: '',
          bio: '',
          relationship: '',
          communication: '',
          topics: '',
          revision: initial.revision,
        ),
      ),
    ),
  );
}

class _TextDraft {
  const _TextDraft(
    this.id,
    this.label,
    this.initial, {
    this.singleLine = false,
  });

  final String id;
  final String label;
  final String initial;
  final bool singleLine;

  int get limit => singleLine ? 60 : 1000;
}

typedef _ProfileChoice<E extends Enum> = ({
  String id,
  String label,
  E? initial,
  List<DropdownMenuItem<E>> items,
});

typedef _ProfileReset<T> = ({
  String id,
  String label,
  String prompt,
  Future<T> Function() execute,
});

class _ProfileEditor<T extends Object, E extends Enum> extends StatefulWidget {
  const _ProfileEditor({
    required this.id,
    required this.title,
    required this.description,
    required this.fields,
    required this.save,
    required this.reset,
    this.choice,
  });

  final String id;
  final String title;
  final String description;
  final List<_TextDraft> fields;
  final Future<T> Function(Map<String, String>, E?) save;
  final _ProfileReset<T> reset;
  final _ProfileChoice<E>? choice;

  @override
  State<_ProfileEditor<T, E>> createState() => _ProfileEditorState<T, E>();
}

class _ProfileEditorState<T extends Object, E extends Enum>
    extends State<_ProfileEditor<T, E>> {
  late final _controllers = {
    for (final field in widget.fields)
      field.id: TextEditingController(text: field.initial),
  };
  late final _anchors = {
    for (final field in widget.fields) field.id: GlobalKey(),
    if (widget.choice case final choice?) choice.id: GlobalKey(),
  };
  late E? _selected = widget.choice?.initial;
  bool _busy = false;
  bool _storageError = false;
  String? _invalidField;

  @override
  void dispose() {
    for (final controller in _controllers.values) {
      controller.dispose();
    }
    super.dispose();
  }

  Future<void> _save() => _persist(
    () => widget.save({
      for (final entry in _controllers.entries) entry.key: entry.value.text,
    }, _selected),
  );

  Future<void> _confirmReset() async {
    if (_busy) return;
    FocusScope.of(context).unfocus();
    final reset = widget.reset;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(reset.prompt),
        content: const Text('此操作只影响这份档案，其他档案、聊天、记忆和养成进度不受影响。'),
        scrollable: true,
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('取消'),
          ),
          FilledButton(
            key: _key('confirm-${reset.id}'),
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('确认'),
          ),
        ],
      ),
    );
    if (mounted && confirmed == true) await _persist(reset.execute);
  }

  Future<void> _persist(Future<T> Function() action) async {
    if (_busy) return;
    FocusScope.of(context).unfocus();
    setState(() {
      _busy = true;
      _storageError = false;
      _invalidField = null;
    });

    final T saved;
    try {
      saved = await action();
    } catch (error) {
      if (mounted) _showError(error);
      return;
    }
    if (mounted) Navigator.of(context).pop<T>(saved);
  }

  void _showError(Object error) {
    const prefix = 'field:';
    final id = error is AnyhowException && error.message.startsWith(prefix)
        ? error.message.substring(prefix.length)
        : null;
    final anchor = _anchors[id];
    setState(() {
      _busy = false;
      _storageError = anchor == null;
      _invalidField = anchor == null ? null : id;
    });
    if (anchor != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || _invalidField != id) return;
        if (anchor.currentContext case final target?) {
          Scrollable.ensureVisible(target, alignment: 0.1);
        }
      });
    }
  }

  Key _key(String id) => Key('${widget.id}-${id.replaceAll('_', '-')}');

  Widget _textField(_TextDraft field) {
    final controller = _controllers[field.id]!;
    String? error;
    if (_invalidField == field.id) {
      error = switch (controller.text) {
        final text when text.contains('\u0000') => '内容包含不支持的字符',
        final text when field.id == 'display_name' && text.trim().isEmpty =>
          '请输入角色名称',
        _ => '不能超过 ${field.limit} 个字符',
      };
    }
    return Padding(
      key: _anchors[field.id],
      padding: const EdgeInsets.only(bottom: 12),
      child: TextFormField(
        key: _key(field.id),
        controller: controller,
        enabled: !_busy,
        minLines: field.singleLine ? 1 : 2,
        maxLines: field.singleLine ? 1 : 4,
        textInputAction: field.singleLine
            ? TextInputAction.next
            : TextInputAction.newline,
        enableIMEPersonalizedLearning: false,
        decoration: InputDecoration(
          labelText: field.label,
          floatingLabelBehavior: FloatingLabelBehavior.always,
          helperText: '最多 ${field.limit} 个字符',
          helperMaxLines: 2,
          errorMaxLines: 2,
        ),
        forceErrorText: error,
        onChanged: (_) {
          if (_invalidField == field.id) setState(() => _invalidField = null);
        },
      ),
    );
  }

  Widget _dropdown(_ProfileChoice<E> choice) => Padding(
    key: _anchors[choice.id],
    padding: const EdgeInsets.only(bottom: 12),
    child: DropdownButtonFormField<E>(
      key: _key(choice.id),
      initialValue: _selected,
      isExpanded: true,
      itemHeight: null,
      decoration: InputDecoration(labelText: choice.label, errorMaxLines: 2),
      forceErrorText: _invalidField == choice.id
          ? '请选择有效的${choice.label}'
          : null,
      items: choice.items,
      onChanged: _busy
          ? null
          : (value) => setState(() {
              _selected = value;
              if (_invalidField == choice.id) _invalidField = null;
            }),
    ),
  );

  @override
  Widget build(BuildContext context) => PopScope<T>(
    canPop: !_busy,
    child: Scaffold(
      appBar: AppBar(title: Text(widget.title)),
      body: SafeArea(
        top: false,
        child: SingleChildScrollView(
          keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
          padding: const EdgeInsets.all(20),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(widget.description),
              const SizedBox(height: 16),
              _textField(widget.fields.first),
              if (widget.choice case final choice?) _dropdown(choice),
              for (final field in widget.fields.skip(1)) _textField(field),
              const SizedBox(height: 8),
              if (_storageError)
                Semantics(
                  liveRegion: true,
                  child: Text(
                    '无法保存档案，请重试。',
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
                ),
              FilledButton(
                key: _key('save'),
                onPressed: _busy ? null : _save,
                child: Text(_busy ? '正在保存…' : '保存'),
              ),
              OutlinedButton(
                key: _key(widget.reset.id),
                onPressed: _busy ? null : _confirmReset,
                child: Text(widget.reset.label),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}
