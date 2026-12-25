import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import 'platform_channel.dart';

enum UpdateCheckStatus { idle, checking, upToDate, updateAvailable, error }

class Day0UpdaterService extends ChangeNotifier {
  static const String _githubLatestReleaseUrl =
      'https://api.github.com/repos/hoangmaituan882-hue/Day0/releases/latest';
  static const Duration _timeout = Duration(seconds: 5);
  static const int _maxBodyBytes = 1024 * 1024;
  static const int _maxRedirects = 5;

  String _currentVersion = '1.0.0';
  bool _versionLoaded = false;
  UpdateCheckStatus _status = UpdateCheckStatus.idle;
  ReleaseInfo? _latestRelease;
  List<ReleaseNoteBlock> _latestNoteBlocks = const [];
  bool _isTrustedDownloadUrl = false;
  bool _hasUpdate = false;
  String? _error;

  int _checkGen = 0;
  bool _disposed = false;

  String get currentVersion => _currentVersion;
  UpdateCheckStatus get status => _status;
  ReleaseInfo? get latestRelease => _latestRelease;
  List<ReleaseNoteBlock> get latestNoteBlocks => _latestNoteBlocks;
  bool get isTrustedDownloadUrl => _isTrustedDownloadUrl;
  bool get hasUpdate => _hasUpdate;
  String? get error => _error;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }

  void _safeNotify() {
    if (!_disposed) {
      notifyListeners();
    }
  }

  static String _normalizeVersion(String raw) {
    var trimmed = raw.trim();
    while (trimmed.startsWith('v') || trimmed.startsWith('V')) {
      trimmed = trimmed.substring(1);
    }
    return trimmed.trim();
  }

  static bool isTrustedGithubUrl(String url) {
    final trimmed = url.trim();
    if (trimmed.isEmpty) return false;
    final uri = Uri.tryParse(trimmed);
    if (uri == null || !uri.hasAuthority) return false;
    if (uri.scheme.toLowerCase() != 'https') return false;
    if (uri.userInfo.isNotEmpty) return false;
    if (uri.hasPort && uri.port != 443) return false;

    final host = uri.host.toLowerCase();
    if (host.isEmpty ||
        host.startsWith('.') ||
        host.endsWith('.') ||
        host.contains('..')) {
      return false;
    }
    return host == 'github.com' ||
        host == 'api.github.com' ||
        host.endsWith('.github.com') ||
        host.endsWith('.githubusercontent.com');
  }

  Future<String> loadCurrentVersion() async {
    final raw = await Day0PlatformChannel.getAppVersion(
      fallback: _currentVersion,
    );
    final normalized = _normalizeVersion(raw);
    final nextVersion = normalized.isEmpty ? '1.0.0' : normalized;
    final changed = nextVersion != _currentVersion;
    _currentVersion = nextVersion;
    _versionLoaded = true;
    if (changed) {
      _safeNotify();
    }
    return _currentVersion;
  }

  ({String title, List<ReleaseNoteBlock> blocks}) bundledNotes(
    Day0Controller controller,
  ) {
    final bridge = controller.bridge;
    if (bridge == null) {
      return (title: 'Day0 v$_currentVersion', blocks: const []);
    }
    return bridge.updaterBundledNotes(controller.prefs.lang);
  }

  bool hasUnskippedUpdate(AppPrefs prefs) {
    if (!_hasUpdate || _latestRelease == null) return false;
    final skipped = _normalizeVersion(prefs.skippedUpdateVersion);
    final latest = _normalizeVersion(_latestRelease!.version);
    return skipped.isEmpty || skipped != latest;
  }

  bool shouldShowWhatsNew(AppPrefs prefs) {
    final cur = _normalizeVersion(_currentVersion);
    if (cur.isEmpty) return false;
    final seen = _normalizeVersion(prefs.lastSeenAnnouncementVersion);
    return seen != cur;
  }

  Future<void> checkForUpdates(
    Day0Controller controller, {
    bool silent = false,
  }) async {
    if (silent && _status != UpdateCheckStatus.idle) {
      return;
    }

    final bridge = controller.bridge;
    final lang = controller.prefs.lang;
    if (bridge == null) {
      if (!silent) {
        _status = UpdateCheckStatus.error;
        _error = lang == AppLang.ja ? '更新モジュールの初期化中です' : '更新组件尚未初始化';
        _safeNotify();
      }
      return;
    }

    if (!_versionLoaded) {
      await loadCurrentVersion();
      if (_disposed) return;
      if (silent && _status != UpdateCheckStatus.idle) {
        return;
      }
    }

    final gen = ++_checkGen;
    _status = UpdateCheckStatus.checking;
    _error = null;
    _safeNotify();

    final platform = Platform.isAndroid
        ? 'android'
        : (Platform.isIOS ? 'ios' : 'windows');

    try {
      final body = await _fetchLatestReleaseJson(lang);
      if (_disposed || gen != _checkGen) return;

      final parsed = bridge.updaterParseRelease(
        raw: body,
        currentVersion: _currentVersion,
        platform: platform,
      );
      final trusted =
          parsed.isTrustedUrl &&
          ((parsed.release.downloadUrl != null &&
                  isTrustedGithubUrl(parsed.release.downloadUrl!)) ||
              isTrustedGithubUrl(parsed.release.htmlUrl));

      _latestRelease = parsed.release;
      _latestNoteBlocks = List<ReleaseNoteBlock>.unmodifiable(
        parsed.noteBlocks,
      );
      _isTrustedDownloadUrl = trusted;
      _hasUpdate = parsed.hasUpdate;
      _error = null;
      _status = parsed.hasUpdate
          ? UpdateCheckStatus.updateAvailable
          : UpdateCheckStatus.upToDate;
      _safeNotify();
    } catch (e) {
      if (_disposed || gen != _checkGen) return;
      if (silent) {
        _status = UpdateCheckStatus.idle;
        _error = null;
      } else {
        _status = UpdateCheckStatus.error;
        _error = _formatError(e, lang);
      }
      _safeNotify();
    }
  }

  Future<bool> openTrustedDownload(ReleaseInfo release) async {
    final downloadUrl = release.downloadUrl?.trim();
    if (downloadUrl != null &&
        downloadUrl.isNotEmpty &&
        isTrustedGithubUrl(downloadUrl)) {
      return Day0PlatformChannel.openUrl(downloadUrl);
    }
    final htmlUrl = release.htmlUrl.trim();
    if (htmlUrl.isNotEmpty && isTrustedGithubUrl(htmlUrl)) {
      return Day0PlatformChannel.openUrl(htmlUrl);
    }
    return false;
  }

  Future<String> _fetchLatestReleaseJson(AppLang lang) async {
    final client = HttpClient()..connectionTimeout = _timeout;
    try {
      return await () async {
        var currentUri = Uri.parse(_githubLatestReleaseUrl);
        for (var hop = 0; hop <= _maxRedirects; hop++) {
          if (!isTrustedGithubUrl(currentUri.toString())) {
            throw _UpdaterHttpException(
              lang == AppLang.ja
                  ? '信頼できない更新 URL が拒否されました'
                  : '已拒绝不受信任的更新地址',
            );
          }

          final req = await client.getUrl(currentUri);
          req.followRedirects = false;
          req.headers.set(
            HttpHeaders.userAgentHeader,
            'Day0-Mobile/$_currentVersion',
          );
          req.headers.set(
            HttpHeaders.acceptHeader,
            'application/vnd.github+json',
          );
          req.headers.set('X-GitHub-Api-Version', '2022-11-28');
          req.headers.set(HttpHeaders.connectionHeader, 'close');

          final resp = await req.close();
          if (resp.statusCode == 301 ||
              resp.statusCode == 302 ||
              resp.statusCode == 303 ||
              resp.statusCode == 307 ||
              resp.statusCode == 308) {
            try {
              await resp.drain<void>();
            } catch (_) {}
            if (hop == _maxRedirects) {
              throw _UpdaterHttpException(
                lang == AppLang.ja
                    ? '更新確認のリダイレクト回数が上限を超えました'
                    : '检查更新重定向次数过多',
              );
            }
            final location = resp.headers
                .value(HttpHeaders.locationHeader)
                ?.trim();
            if (location == null || location.isEmpty) {
              throw _UpdaterHttpException(
                lang == AppLang.ja
                    ? '更新確認のリダイレクト先が無効です'
                    : '检查更新重定向地址无效',
              );
            }
            final Uri nextUri;
            try {
              nextUri = currentUri.resolve(location);
            } on FormatException {
              throw _UpdaterHttpException(
                lang == AppLang.ja
                    ? '更新確認のリダイレクト先が無効です'
                    : '检查更新重定向地址无效',
              );
            }
            if (!isTrustedGithubUrl(nextUri.toString())) {
              throw _UpdaterHttpException(
                lang == AppLang.ja
                    ? '信頼できないリダイレクト先が拒否されました'
                    : '已拒绝不受信任的更新重定向地址',
              );
            }
            currentUri = nextUri;
            continue;
          }

          if (resp.statusCode == 404) {
            throw _UpdaterHttpException(
              lang == AppLang.ja
                  ? 'GitHub に公開リリースが見つかりません'
                  : 'GitHub 仓库尚无正式 Release',
            );
          }
          if (resp.statusCode == 403 || resp.statusCode == 429) {
            throw _UpdaterHttpException(
              lang == AppLang.ja
                  ? 'GitHub API のレート制限に達しました。しばらくしてから再試行してください'
                  : 'GitHub API 速率受限，请稍后重试',
            );
          }
          if (resp.statusCode < 200 || resp.statusCode >= 300) {
            throw _UpdaterHttpException(
              lang == AppLang.ja
                  ? '更新確認に失敗しました (HTTP ${resp.statusCode})'
                  : '检查更新失败 (HTTP ${resp.statusCode})',
            );
          }

          final chunks = <List<int>>[];
          var total = 0;
          await for (final chunk in resp) {
            total += chunk.length;
            if (total > _maxBodyBytes) {
              throw const FormatException(
                'Release response exceeds 1 MB limit',
              );
            }
            chunks.add(chunk);
          }
          if (chunks.isEmpty) return '';
          if (chunks.length == 1) return utf8.decode(chunks.first);
          final merged = List<int>.filled(total, 0);
          var offset = 0;
          for (final chunk in chunks) {
            merged.setRange(offset, offset + chunk.length, chunk);
            offset += chunk.length;
          }
          return utf8.decode(merged);
        }

        throw _UpdaterHttpException(
          lang == AppLang.ja
              ? '更新確認のリダイレクト回数が上限を超えました'
              : '检查更新重定向次数过多',
        );
      }().timeout(_timeout);
    } finally {
      client.close(force: true);
    }
  }

  String _formatError(Object err, AppLang lang) {
    if (err is _UpdaterHttpException) {
      return err.message;
    }
    if (err is TimeoutException) {
      return lang == AppLang.ja ? '更新確認がタイムアウトしました' : '检查更新超时，请稍后重试';
    }
    if (err is SocketException || err is HandshakeException) {
      return lang == AppLang.ja ? 'GitHub に接続できません' : '无法连接到 GitHub，请检查网络';
    }
    return lang == AppLang.ja ? '更新情報の解析に失敗しました' : '解析更新信息失败';
  }
}

class _UpdaterHttpException implements Exception {
  final String message;
  const _UpdaterHttpException(this.message);

  @override
  String toString() => message;
}
