import 'package:flutter/material.dart';

import 'src/rust/api.dart' as rust;

class ModelVerificationPage extends StatefulWidget {
  const ModelVerificationPage({super.key});

  @override
  State<ModelVerificationPage> createState() => _ModelVerificationPageState();
}

class _ModelVerificationPageState extends State<ModelVerificationPage> {
  final _form = GlobalKey<FormState>();
  final _apiBase = TextEditingController();
  final _modelId = TextEditingController();
  final _apiKey = TextEditingController();
  late final AppLifecycleListener _lifecycle;
  rust.ModelOutputField _outputField =
      rust.ModelOutputField.maxCompletionTokens;
  rust.ModelVerification? _active;
  rust.ModelCheck? _result;
  bool _cancelling = false;
  bool _bridgeFailed = false;

  @override
  void initState() {
    super.initState();
    _lifecycle = AppLifecycleListener(onHide: _cancel);
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    _active?.cancel();
    _apiBase.dispose();
    _modelId.dispose();
    _apiKey.dispose();
    super.dispose();
  }

  void _clearResult(String _) {
    if (_result == null && !_bridgeFailed) return;
    setState(() {
      _result = null;
      _bridgeFailed = false;
    });
  }

  Future<void> _verify() async {
    if (_active != null || !_form.currentState!.validate()) return;

    final apiBase = _apiBase.text.trim();
    final modelId = _modelId.text.trim();
    final apiKey = _apiKey.text.trim();
    _apiKey.clear();
    FocusScope.of(context).unfocus();
    rust.ModelVerification? request;
    try {
      request = rust.createModelVerification();
      setState(() {
        _active = request;
        _result = null;
        _bridgeFailed = false;
      });
      final result = await request.verify(
        apiBase: apiBase,
        modelId: modelId,
        apiKey: apiKey,
        outputField: _outputField,
      );
      if (mounted) setState(() => _result = result);
    } catch (_) {
      if (mounted) {
        setState(() {
          _result = null;
          _bridgeFailed = true;
        });
      }
    } finally {
      request?.dispose();
      if (mounted) {
        setState(() {
          _active = null;
          _cancelling = false;
        });
      }
    }
  }

  void _cancel() {
    final request = _active;
    if (request == null || _cancelling) return;
    request.cancel();
    setState(() => _cancelling = true);
  }

  @override
  Widget build(BuildContext context) {
    final idle = _active == null;
    return Scaffold(
      appBar: AppBar(title: const Text('模型接口验证')),
      body: SafeArea(
        top: false,
        child: Form(
          key: _form,
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(20),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                const Text('OpenAI 兼容 Chat Completions · HTTPS / SSE'),
                const SizedBox(height: 16),
                TextFormField(
                  key: const Key('model-api-base'),
                  controller: _apiBase,
                  enabled: idle,
                  keyboardType: TextInputType.url,
                  textInputAction: TextInputAction.next,
                  autocorrect: false,
                  decoration: const InputDecoration(
                    labelText: 'HTTPS API 根地址',
                    helperText: '按服务商文档保留 /v1 等前缀，不填 /chat/completions。',
                    helperMaxLines: 3,
                  ),
                  validator: (value) =>
                      value!.trim().isEmpty ? '请输入 API 根地址' : null,
                  onChanged: _clearResult,
                ),
                const SizedBox(height: 12),
                TextFormField(
                  key: const Key('model-id'),
                  controller: _modelId,
                  enabled: idle,
                  textInputAction: TextInputAction.next,
                  autocorrect: false,
                  decoration: const InputDecoration(labelText: '模型 ID'),
                  validator: (value) =>
                      value!.trim().isEmpty ? '请输入模型 ID' : null,
                  onChanged: _clearResult,
                ),
                const SizedBox(height: 12),
                TextFormField(
                  key: const Key('model-api-key'),
                  controller: _apiKey,
                  enabled: idle,
                  obscureText: true,
                  keyboardType: TextInputType.visiblePassword,
                  autocorrect: false,
                  enableSuggestions: false,
                  enableIMEPersonalizedLearning: false,
                  decoration: const InputDecoration(
                    labelText: 'API Key',
                    helperText: '仅用于本次验证，提交后清空，不保存。',
                    helperMaxLines: 2,
                  ),
                  validator: (value) =>
                      value!.trim().isEmpty ? '请输入 API Key' : null,
                  onChanged: _clearResult,
                ),
                const SizedBox(height: 12),
                DropdownButtonFormField<rust.ModelOutputField>(
                  initialValue: _outputField,
                  isExpanded: true,
                  decoration: const InputDecoration(labelText: '输出上限字段'),
                  items: const [
                    DropdownMenuItem(
                      value: rust.ModelOutputField.maxCompletionTokens,
                      child: Text('max_completion_tokens'),
                    ),
                    DropdownMenuItem(
                      value: rust.ModelOutputField.maxTokens,
                      child: Text('max_tokens'),
                    ),
                  ],
                  onChanged: idle
                      ? (value) {
                          if (value == null) return;
                          setState(() {
                            _outputField = value;
                            _result = null;
                            _bridgeFailed = false;
                          });
                        }
                      : null,
                ),
                const SizedBox(height: 20),
                const Text(
                  '点击验证后，仅向上方服务发送一次「只输出 OK。」、所选模型 ID 和用于鉴权的 Key。'
                  '输出上限为 64 tokens，可能计费；不发送聊天、档案或记忆。',
                ),
                const SizedBox(height: 12),
                FilledButton(
                  key: const Key('verify-model'),
                  onPressed: idle ? _verify : null,
                  child: Text(idle ? '验证模型' : '正在验证…'),
                ),
                if (!idle)
                  OutlinedButton(
                    onPressed: _cancelling ? null : _cancel,
                    child: Text(_cancelling ? '正在停止…' : '停止验证'),
                  ),
                if (_bridgeFailed) const Text('无法执行模型验证，请重新打开此页面再试。'),
                if (_result case final result?) ...[
                  const SizedBox(height: 12),
                  SelectableText(
                    _describe(result),
                    key: const Key('model-report'),
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }

  String _describe(rust.ModelCheck result) {
    switch (result.status) {
      case rust.ModelCheckStatus.completed:
      case rust.ModelCheckStatus.truncated:
        final complete = result.status == rust.ModelCheckStatus.completed;
        return '${complete ? '验证通过：收到完整的文本流（stop）。' : '回复达到输出上限（length），未正常完成。'}\n'
            '用量：${result.usageReported ? '服务已返回' : '未知'}';
      case rust.ModelCheckStatus.cancelled:
        return '已停止等待。已发送的请求仍可能产生费用。';
      case rust.ModelCheckStatus.failed:
        final code = result.failureCode!;
        final hint = switch (code) {
          'invalid_api_base' => '请填写有效的 HTTPS API 根地址，不要包含接口后缀、查询参数或凭据。',
          'invalid_model_id' || 'model_not_found' => '请核对服务商提供的模型 ID。',
          'invalid_api_key' ||
          'not_configured' ||
          'unauthenticated' => '请检查 API Key 是否正确。',
          'provider_forbidden' => '请检查 API Key 的模型访问权限。',
          'endpoint_not_found' || 'not_found' => '请检查 API 根地址及模型 ID。',
          'redirect_blocked' => '服务返回了重定向，请向服务商确认实际 API 根地址。',
          'network' => '无法连接服务，请检查网络及 API 根地址。',
          'tls' => '无法验证服务证书，请检查 HTTPS 地址和证书。',
          'timeout' => '等待服务超时，可以重新输入 Key 后手动验证。',
          'rate_limited' => '请求受到限流，请稍后再试。',
          'quota_exhausted' => '服务额度不足，请检查余额或配额。',
          'limit_unknown' => '服务限制了请求，请检查请求频率和额度。',
          'invalid_request' || 'context_limit' => '服务拒绝了请求，请核对模型和输出上限字段。',
          'upstream_unavailable' => '服务暂不可用，请稍后再试。',
          'protocol_error' ||
          'stream_interrupted' ||
          'empty_output' => '未收到完整的 SSE 文本流，请检查此端点和模型是否支持。',
          'content_filtered' => '服务限制了此次回复内容。',
          _ => '无法完成验证，请检查服务配置后再试。',
        };
        final stage = switch (result.timeoutStage) {
          'connect' => '建立连接',
          'first_text' => '等待首段正文',
          'idle' => '流空闲',
          'total' => '总时限',
          _ => null,
        };
        return [
          '验证未通过：$hint',
          '结果码：$code',
          if (result.httpStatus case final status?) 'HTTP 状态：$status',
          if (stage != null) '超时阶段：$stage',
        ].join('\n');
    }
  }
}
