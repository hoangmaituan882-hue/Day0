import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

@immutable
class PickedBackupFile {
  final String name;
  final String content;

  const PickedBackupFile({required this.name, required this.content});
}

@immutable
class PickedBackupFolder {
  final String uri;
  final String label;

  const PickedBackupFolder({required this.uri, required this.label});
}

class Day0PlatformChannel {
  static const MethodChannel _channel = MethodChannel(
    'dev.day0.mobile/platform',
  );

  static Future<String> getAppVersion({String fallback = '1.1.0'}) async {
    try {
      final raw = await _channel.invokeMethod<String>('getAppVersion');
      final trimmed = raw?.trim() ?? '';
      return trimmed.isEmpty ? fallback : trimmed;
    } on MissingPluginException {
      return fallback;
    } on PlatformException {
      return fallback;
    }
  }

  static Future<bool> openUrl(String url) async {
    final trimmed = url.trim();
    final uri = Uri.tryParse(trimmed);
    final scheme = uri?.scheme.toLowerCase();
    if (uri == null ||
        (scheme != 'https' && scheme != 'http') ||
        uri.host.isEmpty) {
      return false;
    }
    try {
      final opened = await _channel.invokeMethod<bool>('openUrl', {
        'url': trimmed,
      });
      return opened ?? false;
    } on MissingPluginException {
      return false;
    } on PlatformException {
      return false;
    }
  }

  static Future<bool> exportBackupFile({
    required String filename,
    required String content,
    String mimeType = 'application/octet-stream',
  }) async {
    try {
      final saved = await _channel.invokeMethod<bool>('exportBackupFile', {
        'filename': filename,
        'content': content,
        'mimeType': mimeType,
      });
      return saved ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  static Future<PickedBackupFile?> pickBackupFile() async {
    try {
      final res = await _channel.invokeMapMethod<String, dynamic>(
        'pickBackupFile',
      );
      if (res == null) return null;
      final name = res['name'] as String?;
      final content = res['content'] as String?;
      if (name == null || content == null) return null;
      return PickedBackupFile(name: name, content: content);
    } on MissingPluginException {
      return null;
    }
  }

  static Future<bool> shareBackupFile({
    required String filename,
    required String content,
    String mimeType = 'application/octet-stream',
  }) async {
    try {
      final shared = await _channel.invokeMethod<bool>('shareBackupFile', {
        'filename': filename,
        'content': content,
        'mimeType': mimeType,
      });
      return shared ?? false;
    } on MissingPluginException {
      return false;
    }
  }

  static Future<PickedBackupFolder?> pickBackupFolder() async {
    try {
      final res = await _channel.invokeMapMethod<String, dynamic>(
        'pickBackupFolder',
      );
      if (res == null) return null;
      final uri = (res['uri'] as String?)?.trim() ?? '';
      final label = (res['label'] as String?)?.trim() ?? '';
      if (uri.isEmpty) return null;
      return PickedBackupFolder(
        uri: uri,
        label: label.isEmpty ? uri : label,
      );
    } on MissingPluginException {
      return null;
    }
  }

  static Future<bool> writeBackupToFolder({
    required String treeUri,
    required String filename,
    required String content,
    String mimeType = 'application/octet-stream',
  }) async {
    try {
      final written = await _channel.invokeMethod<bool>(
        'writeBackupToFolder',
        {
          'treeUri': treeUri,
          'filename': filename,
          'content': content,
          'mimeType': mimeType,
        },
      );
      return written ?? false;
    } on MissingPluginException {
      return false;
    }
  }
}
