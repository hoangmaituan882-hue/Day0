import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';

import '../bridge/day0_bridge.dart';
import '../models/day0_models.dart';
import '../state/day0_controller.dart';
import 'platform_channel.dart';

enum ServerSyncOutcome { upToDate, pushed, pulled, conflict, error }

@immutable
class ServerSyncConflict {
  final int remoteRev;
  final String remoteRaw;
  final BackupInspectInfo remoteInfo;
  final SyncDiffReport? diff;
  final int localEventsRev;
  final int localTodosRev;

  const ServerSyncConflict({
    required this.remoteRev,
    required this.remoteRaw,
    required this.remoteInfo,
    this.diff,
    this.localEventsRev = -1,
    this.localTodosRev = -1,
  });

  int get itemConflictCount {
    final d = diff;
    if (d == null) return 0;
    final fromSummary = d.summary.conflictsCount;
    final fromLists = d.eventConflicts.length + d.todoConflicts.length;
    return fromSummary > 0 ? fromSummary : fromLists;
  }

  bool get isRollbackOnly =>
      (diff?.remoteRolledBack ?? false) && itemConflictCount == 0;

  int get conflictCount {
    final count = itemConflictCount;
    return count > 0 ? count : 1;
  }
}

@immutable
class ServerSyncResult {
  final ServerSyncOutcome outcome;
  final int? rev;
  final String? message;
  final ServerSyncConflict? conflict;

  const ServerSyncResult({
    required this.outcome,
    this.rev,
    this.message,
    this.conflict,
  });
}

@immutable
class LocalSnapshotEntry {
  final String path;
  final String filename;
  final DateTime createdAtUtc;
  final int eventsCount;
  final int todosCount;
  final bool isSafety;
  final int sizeBytes;

  const LocalSnapshotEntry({
    required this.path,
    required this.filename,
    required this.createdAtUtc,
    required this.eventsCount,
    required this.todosCount,
    required this.isSafety,
    this.sizeBytes = 0,
  });
}

@immutable
class RemoteRevisionEntry {
  final int rev;
  final String exportedAt;
  final String receivedAt;
  final String deviceName;
  final String checksum;
  final String? screenTimeChecksum;
  final int eventsCount;
  final int todosCount;
  final int sizeBytes;

  const RemoteRevisionEntry({
    required this.rev,
    required this.exportedAt,
    required this.receivedAt,
    required this.deviceName,
    required this.checksum,
    this.screenTimeChecksum,
    required this.eventsCount,
    required this.todosCount,
    this.sizeBytes = 0,
  });

  bool get hasScreenTime =>
      screenTimeChecksum != null && screenTimeChecksum!.isNotEmpty;

  factory RemoteRevisionEntry.fromJson(Map<String, dynamic> m) =>
      RemoteRevisionEntry(
        rev: (m['rev'] as num?)?.toInt() ?? 0,
        exportedAt: (m['exported_at'] as String?) ?? '',
        receivedAt: (m['received_at'] as String?) ?? '',
        deviceName: (m['device_name'] as String?) ?? '',
        checksum: (m['checksum'] as String?) ?? '',
        screenTimeChecksum: m['screen_time_checksum'] as String?,
        eventsCount: (m['events_count'] as num?)?.toInt() ?? 0,
        todosCount: (m['todos_count'] as num?)?.toInt() ?? 0,
        sizeBytes: (m['size_bytes'] as num?)?.toInt() ?? 0,
      );
}

class Day0SyncService extends ChangeNotifier {
  static const String _syncedFingerprintKey = 'mobile_synced_fingerprint';
  static const String _syncedPrefsSigKey = 'mobile_synced_prefs_sig';
  static const String _backupFolderLabelKey = 'mobile_backup_folder_label';
  static const String _backupExt = '.day0backup';
  static const Duration _connectTimeout = Duration(seconds: 5);
  static const Duration _syncTimeout = Duration(seconds: 15);
  static const Duration _icsTimeout = Duration(seconds: 10);
  static const int _autoSyncCooldownMs = 5 * 60 * 1000;
  static const int _freshnessCooldownMs = 15 * 1000;
  static const int _maxBackupResponseBytes = 25 * 1024 * 1024;
  static const int _maxLocalBackupFileBytes = 50 * 1024 * 1024;
  static const int _maxIcsResponseBytes = 10 * 1024 * 1024;
  static const int _maxErrorSnippetBytes = 64 * 1024;
  static const int _maxRedirects = 5;
  static const int _headerPeekBytes = 16 * 1024;

  static int _backupConfigEpoch = 0;
  static int _googleConfigEpoch = 0;

  bool _busy = false;
  String? _statusMessage;
  String? _errorMessage;
  ServerSyncConflict? _pendingConflict;
  bool _conflictBannerDismissed = false;
  List<LocalSnapshotEntry> _localSnapshots = const [];
  int _remoteHeadRev = 0;
  int _savedSyncBaseRev = 0;
  List<RemoteRevisionEntry> _remoteRevisions = const <RemoteRevisionEntry>[];
  bool _loadingRevisions = false;
  int _revisionsGen = 0;
  int _lastAutoSyncAttemptMs = 0;
  int _lastAutoSyncUpToDateMs = 0;
  int _lastFreshnessCheckMs = 0;
  String? _lastAutoBackupFingerprint;
  String? _lastMirroredSafUri;
  String? _lastMirroredSafChecksum;
  Day0Bridge? _cachedBridge;
  Day0Controller? _cachedController;
  BackupConfig? _cachedBackupConfig;
  int _cachedBackupEpoch = -1;
  GoogleCalendarConfig? _cachedGoogleConfig;
  int _cachedGoogleEpoch = -1;
  bool _disposed = false;

  bool get isDisposed => _disposed;

  bool get busy => _busy;
  String? get statusMessage => _statusMessage;
  String? get errorMessage => _errorMessage;
  ServerSyncConflict? get pendingConflict => _pendingConflict;
  bool get conflictBannerVisible =>
      _pendingConflict != null && !_conflictBannerDismissed;
  List<LocalSnapshotEntry> get localSnapshots => _localSnapshots;
  int get remoteHeadRev => _remoteHeadRev;
  List<RemoteRevisionEntry> get remoteRevisions => _remoteRevisions;
  bool get loadingRevisions => _loadingRevisions;

  @override
  void dispose() {
    _disposed = true;
    _savedSyncBaseRev = 0;
    _cachedBridge = null;
    _cachedController = null;
    _cachedBackupConfig = null;
    _cachedGoogleConfig = null;
    super.dispose();
  }

  void _saveSyncBase(Day0Controller controller, int rev, {String? raw}) {
    final saved = controller.backupSaveSyncBase(rev, raw: raw);
    _savedSyncBaseRev = rev > 0 && saved > 0 ? saved : 0;
  }

  ServerSyncConflict? refreshConflictDiff(
    Day0Controller controller, {
    bool deferNotify = false,
  }) {
    final cur = _pendingConflict;
    final bridge = controller.bridge;
    if (cur == null || bridge == null || !controller.initialized) {
      return cur;
    }
    if (cur.diff != null &&
        cur.localEventsRev == controller.eventsRev &&
        cur.localTodosRev == controller.todosRev) {
      return cur;
    }
    try {
      final cfg = loadConfig(controller);
      final liveDiff = bridge.backupDiff(
        remoteRaw: cur.remoteRaw,
        remoteRev: cur.remoteRev,
        lastRemoteRev: cfg.lastRemoteRev,
        localEditTs: cfg.lastLocalEditTs,
      );
      final updated = ServerSyncConflict(
        remoteRev: cur.remoteRev,
        remoteRaw: cur.remoteRaw,
        remoteInfo: cur.remoteInfo,
        diff: liveDiff,
        localEventsRev: controller.eventsRev,
        localTodosRev: controller.todosRev,
      );
      _pendingConflict = updated;
      if (deferNotify) {
        scheduleMicrotask(_safeNotify);
      } else {
        _safeNotify();
      }
      return updated;
    } catch (_) {
      return cur;
    }
  }

  void _safeNotify() {
    if (!_disposed) {
      notifyListeners();
    }
  }

  void clearMessages() {
    if (_statusMessage == null && _errorMessage == null) return;
    _statusMessage = null;
    _errorMessage = null;
    _safeNotify();
  }

  void clearConflict() {
    if (_pendingConflict == null && !_conflictBannerDismissed) return;
    _pendingConflict = null;
    _conflictBannerDismissed = false;
    _safeNotify();
  }

  void dismissConflictBanner() {
    if (_conflictBannerDismissed) return;
    _conflictBannerDismissed = true;
    _safeNotify();
  }

  void clearRemoteRevisions() {
    _revisionsGen += 1;
    if (_remoteHeadRev == 0 && _remoteRevisions.isEmpty && !_loadingRevisions) {
      return;
    }
    _remoteHeadRev = 0;
    _remoteRevisions = const <RemoteRevisionEntry>[];
    _loadingRevisions = false;
    _safeNotify();
  }

  String backupFolderLabel(BackupConfig cfg) {
    final saved = cfg.rawExtra[_backupFolderLabelKey];
    if (saved is String && saved.trim().isNotEmpty) {
      return saved.trim();
    }
    final dir = cfg.localDir.trim();
    if (dir.isEmpty) return '';
    if (dir.startsWith('content://')) {
      String decoded;
      try {
        decoded = Uri.decodeComponent(dir);
      } catch (_) {
        decoded = dir;
      }
      final treeIdx = decoded.lastIndexOf('/tree/');
      final tail = treeIdx >= 0 ? decoded.substring(treeIdx + 6) : decoded;
      final colonIdx = tail.indexOf(':');
      if (colonIdx >= 0) {
        final vol = tail.substring(0, colonIdx).trim();
        final rel = tail
            .substring(colonIdx + 1)
            .trim()
            .replaceAll(RegExp(r'^/+|/+$'), '');
        if (rel.isNotEmpty) return rel;
        if (vol.toLowerCase() == 'primary') return 'Internal Storage';
        if (vol.toLowerCase() == 'home') return 'Documents';
        if (vol.isNotEmpty) return vol;
      }
      final parts = tail.split('/').where((s) => s.isNotEmpty).toList();
      return parts.isNotEmpty ? parts.last : dir;
    }
    final normalized = dir.replaceAll('\\', '/').replaceAll(RegExp(r'/+$'), '');
    if (normalized.isEmpty) return dir;
    final idx = normalized.lastIndexOf('/');
    return idx >= 0 ? normalized.substring(idx + 1) : normalized;
  }

  void _syncCacheIdentity(Day0Controller controller, Day0Bridge? bridge) {
    if (bridge == null ||
        !identical(bridge, _cachedBridge) ||
        !identical(controller, _cachedController)) {
      _savedSyncBaseRev = 0;
      _cachedBridge = bridge;
      _cachedController = bridge != null ? controller : null;
      _cachedBackupConfig = null;
      _cachedGoogleConfig = null;
      _cachedBackupEpoch = -1;
      _cachedGoogleEpoch = -1;
    }
  }

  bool _isSameActiveServer(Day0Controller controller, String baseUrl) {
    final freshCfg = loadConfig(controller);
    return freshCfg.hasValidServer && freshCfg.normalizedServerUrl == baseUrl;
  }

  String _syncCancelledMessage(AppLang lang) =>
      lang == AppLang.ja ? 'サーバー同期設定が変更されたため中断しました' : '服务器配置已变更，同步已取消';

  BackupConfig loadConfig(Day0Controller controller) {
    final bridge = controller.bridge;
    _syncCacheIdentity(controller, bridge);
    if (bridge == null) return const BackupConfig();

    final BackupConfig cfg;
    if (_cachedBackupConfig != null &&
        _cachedBackupEpoch == _backupConfigEpoch) {
      cfg = _cachedBackupConfig!;
    } else {
      cfg = bridge.loadBackupConfig();
      _cachedBackupConfig = cfg;
      _cachedBackupEpoch = _backupConfigEpoch;
    }

    final rawFp = cfg.rawExtra[_syncedFingerprintKey];
    final uiFp = controller.mobileUiState.rawExtra[_syncedFingerprintKey];
    final needsFp =
        !(rawFp is String && rawFp.isNotEmpty) &&
        uiFp is String &&
        uiFp.isNotEmpty;

    final rawPrefsSig = cfg.rawExtra[_syncedPrefsSigKey];
    final uiPrefsSig = controller.mobileUiState.rawExtra[_syncedPrefsSigKey];
    final needsPrefsSig =
        !(rawPrefsSig is String && rawPrefsSig.isNotEmpty) &&
        uiPrefsSig is String &&
        uiPrefsSig.isNotEmpty;

    final hasLocalDir = cfg.localDir.trim().isNotEmpty;
    final rawLabel = cfg.rawExtra[_backupFolderLabelKey];
    final uiLabel = controller.mobileUiState.rawExtra[_backupFolderLabelKey];
    final needsLabel =
        hasLocalDir &&
        !(rawLabel is String && rawLabel.trim().isNotEmpty) &&
        uiLabel is String &&
        uiLabel.trim().isNotEmpty;

    if (!needsFp && !needsPrefsSig && !needsLabel) {
      return cfg;
    }
    final mergedExtra = Map<String, dynamic>.from(cfg.rawExtra);
    if (needsFp) {
      mergedExtra[_syncedFingerprintKey] = uiFp;
    }
    if (needsPrefsSig) {
      mergedExtra[_syncedPrefsSigKey] = uiPrefsSig;
    }
    if (needsLabel) {
      mergedExtra[_backupFolderLabelKey] = uiLabel.trim();
    }
    return cfg.copyWith(rawExtra: mergedExtra);
  }

  void saveConfig(
    Day0Controller controller,
    BackupConfig config, {
    bool clearSyncedFingerprint = false,
  }) {
    final bridge = controller.bridge;
    _syncCacheIdentity(controller, bridge);
    if (bridge == null) return;
    final prevCfg = loadConfig(controller);
    final urlChanged =
        prevCfg.normalizedServerUrl != config.normalizedServerUrl;
    final shouldClearFp = urlChanged || clearSyncedFingerprint;

    var effective = config;
    if (prevCfg.localDir.trim() != config.localDir.trim()) {
      _lastMirroredSafUri = null;
      _lastMirroredSafChecksum = null;
    }
    if (urlChanged) {
      final nextExtra = Map<String, dynamic>.from(config.rawExtra)
        ..remove(_syncedFingerprintKey)
        ..remove(_syncedPrefsSigKey);
      effective = config.copyWith(lastRemoteRev: 0, rawExtra: nextExtra);
      _lastAutoSyncAttemptMs = 0;
      _lastAutoSyncUpToDateMs = 0;
      _lastFreshnessCheckMs = 0;
      if (controller.initialized) {
        _saveSyncBase(controller, 0);
      } else {
        _savedSyncBaseRev = 0;
        try {
          bridge.backupSaveSyncBase(0);
        } catch (_) {}
      }
      if (_pendingConflict != null || _conflictBannerDismissed) {
        _pendingConflict = null;
        _conflictBannerDismissed = false;
        _safeNotify();
      }
      clearRemoteRevisions();
    } else if (clearSyncedFingerprint &&
        (config.rawExtra.containsKey(_syncedFingerprintKey) ||
            config.rawExtra.containsKey(_syncedPrefsSigKey))) {
      final nextExtra = Map<String, dynamic>.from(config.rawExtra)
        ..remove(_syncedFingerprintKey)
        ..remove(_syncedPrefsSigKey);
      effective = config.copyWith(rawExtra: nextExtra);
    }

    final hasLocalDir = effective.localDir.trim().isNotEmpty;
    final rawFolderLabel = effective.rawExtra[_backupFolderLabelKey];
    final normalizedLabel =
        (hasLocalDir &&
            rawFolderLabel is String &&
            rawFolderLabel.trim().isNotEmpty)
        ? rawFolderLabel.trim()
        : null;
    if (normalizedLabel == null &&
        effective.rawExtra.containsKey(_backupFolderLabelKey)) {
      final nextExtra = Map<String, dynamic>.from(effective.rawExtra)
        ..remove(_backupFolderLabelKey);
      effective = effective.copyWith(rawExtra: nextExtra);
    } else if (normalizedLabel != null && rawFolderLabel != normalizedLabel) {
      final nextExtra = Map<String, dynamic>.from(effective.rawExtra)
        ..[_backupFolderLabelKey] = normalizedLabel;
      effective = effective.copyWith(rawExtra: nextExtra);
    }

    if (!effective.serverEnabled) {
      _lastAutoSyncAttemptMs = 0;
      _lastAutoSyncUpToDateMs = 0;
      _lastFreshnessCheckMs = 0;
      if (_pendingConflict != null || _conflictBannerDismissed) {
        _pendingConflict = null;
        _conflictBannerDismissed = false;
        _safeNotify();
      }
      clearRemoteRevisions();
    }

    bridge.saveBackupConfig(effective);
    _backupConfigEpoch += 1;
    _cachedBridge = bridge;
    _cachedController = controller;
    _cachedBackupConfig = effective;
    _cachedBackupEpoch = _backupConfigEpoch;

    final curUiExtra = controller.mobileUiState.rawExtra;
    Map<String, dynamic>? nextUiExtra;
    Map<String, dynamic> ensureNextUiExtra() =>
        nextUiExtra ??= Map<String, dynamic>.from(curUiExtra);

    if (shouldClearFp) {
      if (curUiExtra.containsKey(_syncedFingerprintKey)) {
        ensureNextUiExtra().remove(_syncedFingerprintKey);
      }
      if (curUiExtra.containsKey(_syncedPrefsSigKey)) {
        ensureNextUiExtra().remove(_syncedPrefsSigKey);
      }
    } else {
      if (effective.rawExtra.containsKey(_syncedFingerprintKey)) {
        final rawFp = effective.rawExtra[_syncedFingerprintKey];
        if (rawFp is String && rawFp.isNotEmpty) {
          if (curUiExtra[_syncedFingerprintKey] != rawFp) {
            ensureNextUiExtra()[_syncedFingerprintKey] = rawFp;
          }
        } else if (curUiExtra.containsKey(_syncedFingerprintKey)) {
          ensureNextUiExtra().remove(_syncedFingerprintKey);
        }
      }
      if (effective.rawExtra.containsKey(_syncedPrefsSigKey)) {
        final rawSig = effective.rawExtra[_syncedPrefsSigKey];
        if (rawSig is String && rawSig.isNotEmpty) {
          if (curUiExtra[_syncedPrefsSigKey] != rawSig) {
            ensureNextUiExtra()[_syncedPrefsSigKey] = rawSig;
          }
        } else if (curUiExtra.containsKey(_syncedPrefsSigKey)) {
          ensureNextUiExtra().remove(_syncedPrefsSigKey);
        }
      }
    }

    if (normalizedLabel != null) {
      if (curUiExtra[_backupFolderLabelKey] != normalizedLabel) {
        ensureNextUiExtra()[_backupFolderLabelKey] = normalizedLabel;
      }
    } else if (curUiExtra.containsKey(_backupFolderLabelKey)) {
      ensureNextUiExtra().remove(_backupFolderLabelKey);
    }

    if (nextUiExtra != null) {
      final nextUi = controller.mobileUiState.copyWith(rawExtra: nextUiExtra);
      controller.mobileUiState = nextUi;
      bridge.saveMobileUiState(nextUi);
    }
  }

  void recordLocalEdit(Day0Controller controller) {
    if (controller.bridge == null) return;
    final cfg = loadConfig(controller);
    final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
    if (cfg.lastLocalEditTs == nowSec) return;
    saveConfig(controller, cfg.copyWith(lastLocalEditTs: nowSec));
  }

  GoogleCalendarConfig loadGoogleConfig(Day0Controller controller) {
    final bridge = controller.bridge;
    _syncCacheIdentity(controller, bridge);
    if (bridge == null) return const GoogleCalendarConfig();
    if (_cachedGoogleConfig != null &&
        _cachedGoogleEpoch == _googleConfigEpoch) {
      return _cachedGoogleConfig!;
    }
    final cfg = bridge.loadGoogleConfig();
    _cachedGoogleConfig = cfg;
    _cachedGoogleEpoch = _googleConfigEpoch;
    return cfg;
  }

  void saveGoogleConfig(
    Day0Controller controller,
    GoogleCalendarConfig config,
  ) {
    final bridge = controller.bridge;
    _syncCacheIdentity(controller, bridge);
    if (bridge == null) return;
    bridge.saveGoogleConfig(config);
    _googleConfigEpoch += 1;
    _cachedBridge = bridge;
    _cachedController = controller;
    _cachedGoogleConfig = config;
    _cachedGoogleEpoch = _googleConfigEpoch;
  }

  String _readSyncedFingerprint(BackupConfig cfg, Day0Controller controller) {
    final fromCfg = cfg.rawExtra[_syncedFingerprintKey];
    if (fromCfg is String && fromCfg.isNotEmpty) {
      return fromCfg;
    }
    final fromUi = controller.mobileUiState.rawExtra[_syncedFingerprintKey];
    if (fromUi is String && fromUi.isNotEmpty) {
      return fromUi;
    }
    return '';
  }

  String _readSyncedPrefsSig(BackupConfig cfg, Day0Controller controller) {
    final fromCfg = cfg.rawExtra[_syncedPrefsSigKey];
    if (fromCfg is String && fromCfg.isNotEmpty) {
      return fromCfg;
    }
    final fromUi = controller.mobileUiState.rawExtra[_syncedPrefsSigKey];
    if (fromUi is String && fromUi.isNotEmpty) {
      return fromUi;
    }
    return '';
  }

  String _prefsSignatureFromBackupRaw(String raw) {
    try {
      final decoded = jsonDecode(raw);
      if (decoded is Map<String, dynamic>) {
        final data = decoded['data'];
        if (data is Map<String, dynamic>) {
          final prefsMap = data['prefs'];
          if (prefsMap is Map<String, dynamic>) {
            return AppPrefs.fromJson(prefsMap).syncableSignature;
          }
        }
      }
    } catch (_) {}
    return '';
  }

  String _effectiveDeviceName(BackupConfig cfg) {
    final trimmed = cfg.deviceName.trim();
    return trimmed.isEmpty ? 'Day0-Mobile' : trimmed;
  }

  Future<String> resolveBackupsDir(BackupConfig config) async {
    final custom = config.localDir.trim();
    if (custom.isNotEmpty && !custom.startsWith('content://')) {
      return custom;
    }
    final docs = await getApplicationDocumentsDirectory();
    return '${docs.path}${Platform.pathSeparator}backups';
  }

  Future<List<LocalSnapshotEntry>> refreshLocalSnapshots(
    Day0Controller controller,
  ) async {
    final cfg = loadConfig(controller);
    final dirPath = await resolveBackupsDir(cfg);
    final entries = await _scanLocalSnapshots(dirPath);
    _localSnapshots = List<LocalSnapshotEntry>.unmodifiable(entries);
    _safeNotify();
    return _localSnapshots;
  }

  Future<LocalSnapshotEntry?> createLocalSnapshot(
    Day0Controller controller, {
    bool isSafety = false,
  }) async {
    if (_busy) return null;
    if (controller.bridge == null) return null;
    final lang = controller.prefs.lang;

    _busy = true;
    _errorMessage = null;
    _safeNotify();
    try {
      return await _createLocalSnapshotLocked(controller, isSafety: isSafety);
    } catch (e) {
      final formatted = formatError(e, lang);
      _errorMessage = formatted;
      throw _SyncException(formatted);
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<LocalSnapshotEntry?> _createLocalSnapshotLocked(
    Day0Controller controller, {
    bool isSafety = false,
    bool deduplicateSafMirror = false,
  }) async {
    final bridge = controller.bridge;
    if (bridge == null) return null;

    final cfg = loadConfig(controller);
    final dirPath = await resolveBackupsDir(cfg);
    final dir = Directory(dirPath);
    if (!await dir.exists()) {
      await dir.create(recursive: true);
    }

    final exported = bridge.backupExport(deviceName: _effectiveDeviceName(cfg));
    final prefix = isSafety ? 'day0-pre-restore' : 'day0-auto';
    final stamp = _formatFileTimestamp(DateTime.now());
    var filename = '$prefix-$stamp$_backupExt';
    var fullPath = '$dirPath${Platform.pathSeparator}$filename';
    var seq = 2;
    while (await File(fullPath).exists() && seq < 1000) {
      filename = '$prefix-$stamp-$seq$_backupExt';
      fullPath = '$dirPath${Platform.pathSeparator}$filename';
      seq += 1;
    }

    await _writeFileAtomic(fullPath, exported.json);

    if (!isSafety) {
      final customTreeUri = cfg.localDir.trim();
      if (customTreeUri.startsWith('content://')) {
        final safChecksum =
            '${exported.checksum}|${exported.screenTimeChecksum ?? ''}';
        final alreadyMirrored =
            deduplicateSafMirror &&
            exported.checksum.isNotEmpty &&
            _lastMirroredSafUri == customTreeUri &&
            _lastMirroredSafChecksum == safChecksum;
        if (!alreadyMirrored) {
          final lang = controller.prefs.lang;
          try {
            final mirrored = await Day0PlatformChannel.writeBackupToFolder(
              treeUri: customTreeUri,
              filename: filename,
              content: exported.json,
            );
            if (mirrored) {
              _lastMirroredSafUri = customTreeUri;
              _lastMirroredSafChecksum = safChecksum;
            } else if (Platform.isAndroid &&
                !Platform.environment.containsKey('FLUTTER_TEST')) {
              _errorMessage = lang == AppLang.ja
                  ? 'ローカルに保存しましたが、指定フォルダへの書き出しに失敗しました'
                  : '已保存本地快照，但写入外部备份文件夹失败';
            }
          } on PlatformException catch (e) {
            if (e.code == 'PERMISSION_LOST') {
              _errorMessage = lang == AppLang.ja
                  ? 'ローカルに保存しましたが、指定フォルダの権限が失効しました。再選択してください'
                  : '已保存本地快照，但外部备份文件夹权限已失效，请重新选择';
            } else {
              _errorMessage = lang == AppLang.ja
                  ? 'ローカルに保存しましたが、指定フォルダへの書き出しに失敗しました'
                  : '已保存本地快照，但写入外部备份文件夹失败';
            }
          } catch (_) {
            _errorMessage = lang == AppLang.ja
                ? 'ローカルに保存しましたが、指定フォルダへの書き出しに失敗しました'
                : '已保存本地快照，但写入外部备份文件夹失败';
          }
        }
      }

      final existing = await _scanLocalSnapshots(dirPath);
      if (existing.isNotEmpty) {
        final slots = existing
            .map(
              (e) => BackupSnapshotSlot(
                id: e.filename,
                createdAtUtc: e.createdAtUtc,
                isSafety: e.isSafety,
              ),
            )
            .toList();
        final prunedIds = bridge.backupGfsPrune(slots).toSet();
        if (prunedIds.isNotEmpty) {
          for (final item in existing) {
            if (prunedIds.contains(item.filename)) {
              try {
                await File(item.path).delete();
              } catch (_) {}
            }
          }
        }
      }
      final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
      final freshCfg = loadConfig(controller);
      saveConfig(controller, freshCfg.copyWith(lastLocalBackupTs: nowSec));
    }

    final refreshed = await refreshLocalSnapshots(controller);
    for (final entry in refreshed) {
      if (entry.filename == filename) {
        return entry;
      }
    }
    final createdAt =
        DateTime.tryParse(exported.exportedAt.trim())?.toUtc() ??
        DateTime.now().toUtc();
    return LocalSnapshotEntry(
      path: fullPath,
      filename: filename,
      createdAtUtc: createdAt,
      eventsCount: exported.eventsCount,
      todosCount: exported.todosCount,
      isSafety: isSafety,
      sizeBytes: utf8.encode(exported.json).length,
    );
  }

  Future<bool> runAutoBackupIfNeeded(
    Day0Controller controller, {
    bool force = false,
  }) async {
    if (_busy) return false;
    final bridge = controller.bridge;
    if (bridge == null) return false;

    final cfg = loadConfig(controller);
    if (!force && !cfg.autoEnabled) {
      return false;
    }

    final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
    final intervalSecs = cfg.interval == BackupInterval.daily ? 86400 : 3600;
    if (!force &&
        cfg.lastLocalBackupTs > 0 &&
        (nowSec - cfg.lastLocalBackupTs) < intervalSecs) {
      return false;
    }

    final fp =
        '${bridge.backupFingerprint()}|${controller.syncablePrefsSignature}';
    if (!force &&
        cfg.lastLocalBackupTs > 0 &&
        _lastAutoBackupFingerprint != null &&
        _lastAutoBackupFingerprint == fp) {
      return false;
    }

    _busy = true;
    _safeNotify();
    try {
      final created = await _createLocalSnapshotLocked(
        controller,
        isSafety: false,
        deduplicateSafMirror: !force,
      );
      if (created != null) {
        _lastAutoBackupFingerprint = fp;
        return true;
      }
      return false;
    } catch (_) {
      return false;
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<String> readLocalSnapshotRaw(String path) async {
    final file = File(path);
    final stat = await file.stat();
    if (stat.type != FileSystemEntityType.file) {
      throw const FileSystemException('Snapshot file not found');
    }
    if (stat.size > _maxLocalBackupFileBytes) {
      throw const FormatException('Backup file exceeds 50 MB limit');
    }
    final bytes = await file.readAsBytes();
    if (bytes.length > _maxLocalBackupFileBytes) {
      throw const FormatException('Backup file exceeds 50 MB limit');
    }
    return utf8.decode(bytes);
  }

  Future<bool> exportBackupFile(Day0Controller controller) async {
    if (_busy) return false;
    final bridge = controller.bridge;
    if (bridge == null) return false;
    final lang = controller.prefs.lang;

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    try {
      final cfg = loadConfig(controller);
      final exported = bridge.backupExport(
        deviceName: _effectiveDeviceName(cfg),
      );
      final filename =
          'day0-backup-${_formatFileTimestamp(DateTime.now())}$_backupExt';
      final ok = await Day0PlatformChannel.exportBackupFile(
        filename: filename,
        content: exported.json,
        mimeType: 'application/octet-stream',
      );
      if (ok) {
        _statusMessage = lang == AppLang.ja
            ? 'バックアップを書き出しました'
            : '已导出备份文件';
      }
      return ok;
    } catch (e) {
      _errorMessage = formatError(e, lang);
      return false;
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<bool> shareBackupFileNow(Day0Controller controller) async {
    if (_busy) return false;
    final bridge = controller.bridge;
    if (bridge == null) return false;
    final lang = controller.prefs.lang;

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    try {
      final cfg = loadConfig(controller);
      final exported = bridge.backupExport(
        deviceName: _effectiveDeviceName(cfg),
      );
      final stamp = _formatFileTimestamp(DateTime.now());
      final filename = 'day0-backup-$stamp$_backupExt';
      final ok = await Day0PlatformChannel.shareBackupFile(
        filename: filename,
        content: exported.json,
        mimeType: 'application/octet-stream',
      );
      if (ok) {
        _statusMessage = lang == AppLang.ja
            ? 'バックアップを共有しました'
            : '已调起系统分享备份';
      }
      return ok;
    } catch (e) {
      _errorMessage = formatError(e, lang);
      return false;
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<bool> deleteLocalSnapshot(
    Day0Controller controller,
    LocalSnapshotEntry entry,
  ) async {
    if (_busy) return false;
    final lang = controller.prefs.lang;

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    try {
      final cfg = loadConfig(controller);
      final dirPath = await resolveBackupsDir(cfg);
      final dir = Directory(dirPath);
      if (!await dir.exists()) {
        await refreshLocalSnapshots(controller);
        return false;
      }

      final canonicalDir = await dir.resolveSymbolicLinks();
      final basename = _basename(entry.path);
      if (basename.isEmpty ||
          basename != entry.filename ||
          basename.contains('..') ||
          !basename.toLowerCase().endsWith(_backupExt)) {
        throw _SyncException(
          lang == AppLang.ja ? '無効なスナップショットパスです' : '无效的快照文件路径',
        );
      }
      if (await FileSystemEntity.isLink(entry.path)) {
        throw _SyncException(
          lang == AppLang.ja ? '無効なスナップショットパスです' : '无效的快照文件路径',
        );
      }

      final file = File(entry.path);
      final parent = file.parent;
      if (!await parent.exists()) {
        throw _SyncException(
          lang == AppLang.ja ? '無効なスナップショットパスです' : '无效的快照文件路径',
        );
      }
      final canonicalParent = await parent.resolveSymbolicLinks();
      if (!_pathsEqual(canonicalParent, canonicalDir)) {
        throw _SyncException(
          lang == AppLang.ja ? '無効なスナップショットパスです' : '无效的快照文件路径',
        );
      }

      if (!await file.exists()) {
        await refreshLocalSnapshots(controller);
        return false;
      }
      final canonicalFile = await file.resolveSymbolicLinks();
      final canonicalFileParent = File(canonicalFile).parent.path;
      if (!_pathsEqual(canonicalFileParent, canonicalDir)) {
        throw _SyncException(
          lang == AppLang.ja ? '無効なスナップショットパスです' : '无效的快照文件路径',
        );
      }
      await file.delete();
      await refreshLocalSnapshots(controller);
      _statusMessage = lang == AppLang.ja ? 'スナップショットを削除しました' : '已删除本地快照';
      return true;
    } catch (e) {
      _errorMessage = formatError(e, lang);
      return false;
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<({String name, String raw, BackupInspectInfo info})?>
  pickAndInspectBackup(Day0Controller controller) async {
    if (_busy) return null;
    final bridge = controller.bridge;
    if (bridge == null) return null;
    final lang = controller.prefs.lang;

    _busy = true;
    _errorMessage = null;
    _safeNotify();

    try {
      final picked = await Day0PlatformChannel.pickBackupFile();
      if (picked == null) return null;
      final info = bridge.backupInspect(picked.content);
      return (name: picked.name, raw: picked.content, info: info);
    } catch (e) {
      final formatted = formatError(e, lang);
      _errorMessage = formatted;
      throw _SyncException(formatted);
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<({int restoredEvents, int restoredTodos})> restoreBackupRaw(
    Day0Controller controller, {
    required String raw,
    required RestoreMode mode,
  }) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      throw _SyncException(_busyMessage(lang));
    }
    final bridge = controller.bridge;
    if (bridge == null) {
      throw _SyncException(
        lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化',
      );
    }

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    try {
      final cfg = loadConfig(controller);
      final safetyDir = await resolveBackupsDir(cfg);
      final res = controller.backupRestore(
        raw: raw,
        mode: mode,
        safetyBackupDir: safetyDir,
        deviceName: _effectiveDeviceName(cfg),
      );
      _saveSyncBase(controller, 0);
      _pendingConflict = null;
      _conflictBannerDismissed = false;
      _lastAutoBackupFingerprint = null;
      final freshCfg = loadConfig(controller);
      saveConfig(controller, freshCfg, clearSyncedFingerprint: true);
      await refreshLocalSnapshots(controller);
      final afterLang = controller.prefs.lang;
      _statusMessage = afterLang == AppLang.ja
          ? '予定 ${res.restoredEvents}件  タスク ${res.restoredTodos}件を復元しました'
          : '已恢复 ${res.restoredEvents} 条日程、${res.restoredTodos} 条待办';
      return (
        restoredEvents: res.restoredEvents,
        restoredTodos: res.restoredTodos,
      );
    } catch (e) {
      final formatted = formatError(e, lang);
      _errorMessage = formatted;
      throw _SyncException(formatted);
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<int> uploadBackupJson({
    required String serverUrl,
    required String token,
    required String bodyJson,
    int? expectedHeadRev,
    AppLang lang = AppLang.zh,
  }) async {
    final base = _normalizeServerBaseUrl(serverUrl, lang);
    final tok = _requireToken(token, lang);
    final uri = Uri.parse('$base/api/backups');
    final resp = await _httpRequest(
      method: 'POST',
      uri: uri,
      headers: {
        HttpHeaders.authorizationHeader: 'Bearer $tok',
        HttpHeaders.contentTypeHeader: 'application/json; charset=utf-8',
        if (expectedHeadRev != null) 'X-Expected-Head-Rev': '$expectedHeadRev',
      },
      body: bodyJson,
      timeout: _syncTimeout,
      maxResponseBytes: _maxBackupResponseBytes,
      allowRedirects: false,
      lang: lang,
    );
    if (resp.statusCode == 200 || resp.statusCode == 201) {
      final dynamic decoded;
      try {
        decoded = jsonDecode(resp.body);
      } on FormatException {
        throw _SyncException(_invalidServerResponseMessage(lang));
      }
      if (decoded is Map<String, dynamic> && decoded['rev'] is num) {
        final rev = (decoded['rev'] as num).toInt();
        if (rev > 0) return rev;
      }
      throw _SyncException(_invalidServerResponseMessage(lang));
    }
    if (resp.statusCode == 409) {
      var headRev = 0;
      try {
        final decoded = jsonDecode(resp.body);
        if (decoded is Map<String, dynamic> && decoded['head_rev'] is num) {
          final parsed = (decoded['head_rev'] as num).toInt();
          if (parsed >= 0) headRev = parsed;
        }
      } catch (_) {}
      throw _HeadConflictException(headRev);
    }
    throw _SyncException(
      _statusErrorMessage(resp.statusCode, lang, isLatestEndpoint: false),
    );
  }

  Future<String> downloadLatestBackupJson({
    required String serverUrl,
    required String token,
    AppLang lang = AppLang.zh,
  }) async {
    final base = _normalizeServerBaseUrl(serverUrl, lang);
    final tok = _requireToken(token, lang);
    final uri = Uri.parse('$base/api/backups/latest');
    final resp = await _httpRequest(
      method: 'GET',
      uri: uri,
      headers: {HttpHeaders.authorizationHeader: 'Bearer $tok'},
      timeout: _syncTimeout,
      maxResponseBytes: _maxBackupResponseBytes,
      allowRedirects: false,
      lang: lang,
    );
    if (resp.statusCode == 200) {
      return resp.body;
    }
    throw _SyncException(
      _statusErrorMessage(resp.statusCode, lang, isLatestEndpoint: true),
    );
  }

  Future<String> downloadRevisionJson({
    required String serverUrl,
    required String token,
    required int rev,
    AppLang lang = AppLang.zh,
  }) async {
    final base = _normalizeServerBaseUrl(serverUrl, lang);
    final tok = _requireToken(token, lang);
    if (rev <= 0) {
      throw _SyncException(
        lang == AppLang.ja ? 'バックアップバージョンが無効です' : '无效的云端备份版本号',
      );
    }
    final uri = Uri.parse('$base/api/backups/$rev');
    final resp = await _httpRequest(
      method: 'GET',
      uri: uri,
      headers: {HttpHeaders.authorizationHeader: 'Bearer $tok'},
      timeout: _syncTimeout,
      maxResponseBytes: _maxBackupResponseBytes,
      allowRedirects: false,
      lang: lang,
    );
    if (resp.statusCode == 200) {
      return resp.body;
    }
    if (resp.statusCode == 404) {
      throw _SyncException(
        lang == AppLang.ja
            ? '指定されたクラウド版 (#$rev) が見つかりません (HTTP 404)'
            : '云端未找到该备份版本 (#$rev) (HTTP 404)',
      );
    }
    throw _SyncException(
      _statusErrorMessage(resp.statusCode, lang, isLatestEndpoint: false),
    );
  }

  Future<int> promoteBackupRevision({
    required String serverUrl,
    required String token,
    required int rev,
    AppLang lang = AppLang.zh,
  }) async {
    final base = _normalizeServerBaseUrl(serverUrl, lang);
    final tok = _requireToken(token, lang);
    final uri = Uri.parse('$base/api/backups/$rev/promote');
    final resp = await _httpRequest(
      method: 'POST',
      uri: uri,
      headers: {
        HttpHeaders.authorizationHeader: 'Bearer $tok',
        HttpHeaders.contentTypeHeader: 'application/json; charset=utf-8',
      },
      body: '',
      timeout: _syncTimeout,
      maxResponseBytes: _maxBackupResponseBytes,
      allowRedirects: false,
      lang: lang,
    );
    if (resp.statusCode == 200) {
      final dynamic decoded;
      try {
        decoded = jsonDecode(resp.body);
      } on FormatException {
        throw _SyncException(_invalidServerResponseMessage(lang));
      }
      if (decoded is Map<String, dynamic> && decoded['head_rev'] is num) {
        final headRev = (decoded['head_rev'] as num).toInt();
        if (headRev > 0) return headRev;
      }
      throw _SyncException(_invalidServerResponseMessage(lang));
    }
    throw _SyncException(
      _statusErrorMessage(resp.statusCode, lang, isLatestEndpoint: false),
    );
  }

  Future<({int headRev, List<RemoteRevisionEntry> revisions})>
  _fetchServerBackupIndex({
    required String serverUrl,
    required String token,
    required AppLang lang,
  }) async {
    final base = _normalizeServerBaseUrl(serverUrl, lang);
    final tok = _requireToken(token, lang);
    final uri = Uri.parse('$base/api/backups');
    final resp = await _httpRequest(
      method: 'GET',
      uri: uri,
      headers: {HttpHeaders.authorizationHeader: 'Bearer $tok'},
      timeout: _syncTimeout,
      maxResponseBytes: _maxBackupResponseBytes,
      allowRedirects: false,
      lang: lang,
    );
    if (resp.statusCode == 200) {
      final dynamic decoded;
      try {
        decoded = jsonDecode(resp.body);
      } on FormatException {
        throw _SyncException(_invalidServerResponseMessage(lang));
      }
      if (decoded is Map<String, dynamic> && decoded['revisions'] is List) {
        final rawHead = decoded['head_rev'];
        final int headRev;
        if (rawHead == null) {
          headRev = 0;
        } else if (rawHead is num) {
          headRev = rawHead.toInt();
          if (headRev < 0) {
            throw _SyncException(_invalidServerResponseMessage(lang));
          }
        } else {
          throw _SyncException(_invalidServerResponseMessage(lang));
        }

        final revisions = <RemoteRevisionEntry>[];
        for (final item in decoded['revisions'] as List<dynamic>) {
          if (item is Map<String, dynamic>) {
            revisions.add(RemoteRevisionEntry.fromJson(item));
          } else if (item is Map) {
            revisions.add(
              RemoteRevisionEntry.fromJson(Map<String, dynamic>.from(item)),
            );
          }
        }
        revisions.sort((a, b) => b.rev.compareTo(a.rev));
        return (headRev: headRev, revisions: revisions);
      }
      throw _SyncException(_invalidServerResponseMessage(lang));
    }
    throw _SyncException(
      _statusErrorMessage(resp.statusCode, lang, isLatestEndpoint: false),
    );
  }

  Future<int> _fetchServerHeadRev({
    required String serverUrl,
    required String token,
    required AppLang lang,
  }) async {
    final index = await _fetchServerBackupIndex(
      serverUrl: serverUrl,
      token: token,
      lang: lang,
    );
    return index.headRev;
  }

  Future<({int headRev, List<RemoteRevisionEntry> revisions})>
  listServerRevisions(Day0Controller controller) async {
    final gen = ++_revisionsGen;
    final lang = controller.prefs.lang;
    final cfg = loadConfig(controller);
    if (!cfg.hasValidServer) {
      _remoteHeadRev = 0;
      _remoteRevisions = const <RemoteRevisionEntry>[];
      _loadingRevisions = false;
      _safeNotify();
      return (headRev: 0, revisions: _remoteRevisions);
    }

    _loadingRevisions = true;
    _safeNotify();
    final baseUrl = cfg.normalizedServerUrl;
    try {
      final res = await _fetchServerBackupIndex(
        serverUrl: baseUrl,
        token: cfg.serverToken.trim(),
        lang: lang,
      );
      if (gen != _revisionsGen || !_isSameActiveServer(controller, baseUrl)) {
        return (headRev: _remoteHeadRev, revisions: _remoteRevisions);
      }
      final unmodifiable = List<RemoteRevisionEntry>.unmodifiable(
        res.revisions,
      );
      _remoteHeadRev = res.headRev;
      _remoteRevisions = unmodifiable;
      _errorMessage = null;
      return (headRev: res.headRev, revisions: unmodifiable);
    } catch (e) {
      if (gen != _revisionsGen || !_isSameActiveServer(controller, baseUrl)) {
        return (headRev: _remoteHeadRev, revisions: _remoteRevisions);
      }
      final formatted = formatError(e, lang);
      _errorMessage = formatted;
      throw _SyncException(formatted);
    } finally {
      if (gen == _revisionsGen) {
        _loadingRevisions = false;
        _safeNotify();
      }
    }
  }

  Future<({String name, String raw, BackupInspectInfo info, int rev})>
  fetchAndInspectServerRevision(Day0Controller controller, int rev) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      throw _SyncException(_busyMessage(lang));
    }
    final bridge = controller.bridge;
    if (bridge == null) {
      throw _SyncException(
        lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化',
      );
    }
    final cfg = loadConfig(controller);
    if (!cfg.hasValidServer) {
      throw _SyncException(
        lang == AppLang.ja
            ? 'サーバー同期を有効にし、URL とトークンを入力してください'
            : '请先启用并填写有效的服务器地址和访问令牌',
      );
    }

    _busy = true;
    _errorMessage = null;
    _safeNotify();

    try {
      final raw = await downloadRevisionJson(
        serverUrl: cfg.normalizedServerUrl,
        token: cfg.serverToken.trim(),
        rev: rev,
        lang: lang,
      );
      final info = bridge.backupInspect(raw);
      return (name: 'Rev #$rev', raw: raw, info: info, rev: rev);
    } catch (e) {
      final formatted = formatError(e, lang);
      _errorMessage = formatted;
      throw _SyncException(formatted);
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<int> promoteServerRevision(Day0Controller controller, int rev) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      throw _SyncException(_busyMessage(lang));
    }
    final cfg = loadConfig(controller);
    if (!cfg.hasValidServer) {
      throw _SyncException(
        lang == AppLang.ja
            ? 'サーバー同期を有効にし、URL とトークンを入力してください'
            : '请先启用并填写有效的服务器地址和访问令牌',
      );
    }

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    final baseUrl = cfg.normalizedServerUrl;
    try {
      final newHeadRev = await promoteBackupRevision(
        serverUrl: baseUrl,
        token: cfg.serverToken.trim(),
        rev: rev,
        lang: lang,
      );
      if (!_isSameActiveServer(controller, baseUrl)) {
        return newHeadRev;
      }
      _remoteHeadRev = newHeadRev;
      try {
        await listServerRevisions(controller);
      } catch (_) {
        _errorMessage = null;
      }
      if (_isSameActiveServer(controller, baseUrl)) {
        _statusMessage = lang == AppLang.ja
            ? 'クラウドの最新を Rev #$newHeadRev に切り替えました'
            : '已将云端当前版本切换为 #$newHeadRev';
      }
      return newHeadRev;
    } catch (e) {
      final formatted = formatError(e, lang);
      if (_isSameActiveServer(controller, baseUrl)) {
        _errorMessage = formatted;
      }
      throw _SyncException(formatted);
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<bool> checkServerFreshnessIfNeeded(
    Day0Controller controller, {
    bool force = false,
  }) async {
    if (_busy || _pendingConflict != null) return false;
    if (controller.bridge == null || !controller.initialized) return false;

    final cfg = loadConfig(controller);
    if (!cfg.hasValidServer) {
      return false;
    }

    final nowMs = DateTime.now().toUtc().millisecondsSinceEpoch;
    if (!force &&
        _lastFreshnessCheckMs > 0 &&
        (nowMs - _lastFreshnessCheckMs) < _freshnessCooldownMs) {
      return false;
    }

    _lastFreshnessCheckMs = nowMs;
    final res = await _syncWithServer(controller, silent: true);
    final changed =
        res.outcome == ServerSyncOutcome.pushed ||
        res.outcome == ServerSyncOutcome.pulled;
    if (res.outcome == ServerSyncOutcome.upToDate) {
      if (_statusMessage != null) {
        _statusMessage = null;
        _safeNotify();
      }
    }
    return changed;
  }

  Future<bool> runAutoSyncIfNeeded(Day0Controller controller) async {
    if (_busy) return false;
    if (controller.bridge == null) return false;

    final cfg = loadConfig(controller);
    if (!cfg.autoEnabled || !cfg.hasValidServer) {
      return false;
    }

    final nowMs = DateTime.now().toUtc().millisecondsSinceEpoch;
    final intervalSecs = cfg.interval == BackupInterval.daily ? 86400 : 3600;
    final intervalMs = intervalSecs * 1000;
    if (_lastAutoSyncUpToDateMs > 0 &&
        (nowMs - _lastAutoSyncUpToDateMs) < intervalMs) {
      return false;
    }
    if (_lastAutoSyncAttemptMs > 0 &&
        (nowMs - _lastAutoSyncAttemptMs) < _autoSyncCooldownMs) {
      return false;
    }

    final nowSec = nowMs ~/ 1000;
    if (cfg.lastRemoteBackupTs > 0 &&
        (nowSec - cfg.lastRemoteBackupTs) < intervalSecs) {
      return false;
    }

    _lastAutoSyncAttemptMs = nowMs;
    final res = await _syncWithServer(controller, silent: true);
    final changed =
        res.outcome == ServerSyncOutcome.pushed ||
        res.outcome == ServerSyncOutcome.pulled;
    if (res.outcome == ServerSyncOutcome.upToDate) {
      _lastAutoSyncUpToDateMs = DateTime.now().toUtc().millisecondsSinceEpoch;
      if (_statusMessage != null) {
        _statusMessage = null;
        _safeNotify();
      }
    } else if (changed) {
      _lastAutoSyncAttemptMs = 0;
      _lastAutoSyncUpToDateMs = 0;
    }
    return changed;
  }

  Future<ServerSyncResult> _resolveDivergenceOrConflict({
    required Day0Controller controller,
    required String baseUrl,
    required String token,
    required int latestRev,
    required String remoteRaw,
    required BackupInspectInfo remoteInfo,
    required String latestLocalFp,
    required AppLang lang,
    required bool silent,
    required bool allowAutoMerge,
    bool fromHeadConflict = false,
  }) async {
    final bridge = controller.bridge;
    if (bridge == null) {
      final msg = lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化';
      _errorMessage = msg;
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }
    if (!_isSameActiveServer(controller, baseUrl)) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _syncCancelledMessage(lang),
      );
    }

    var liveCfg = loadConfig(controller);
    var diff = bridge.backupDiff(
      remoteRaw: remoteRaw,
      remoteRev: latestRev,
      lastRemoteRev: liveCfg.lastRemoteRev,
      localEditTs: liveCfg.lastLocalEditTs,
    );

    if (allowAutoMerge && diff.canAutoMerge) {
      final deviceName = _effectiveDeviceName(liveCfg);
      final safetyDir = await resolveBackupsDir(liveCfg);
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }

      // If local state changed while downloading/preparing safety dir, re-diff against live state.
      final curFp = bridge.backupFingerprint();
      if (curFp != latestLocalFp) {
        liveCfg = loadConfig(controller);
        diff = bridge.backupDiff(
          remoteRaw: remoteRaw,
          remoteRev: latestRev,
          lastRemoteRev: liveCfg.lastRemoteRev,
          localEditTs: liveCfg.lastLocalEditTs,
        );
      }

      if (diff.canAutoMerge) {
        var localApplied = false;
        try {
          final resolved = controller.backupResolveConflict(
            remoteRaw: remoteRaw,
            remoteRev: latestRev,
            lastRemoteRev: liveCfg.lastRemoteRev,
            localEditTs: liveCfg.lastLocalEditTs,
            resolution: const ConflictResolutionRequest(),
            safetyBackupDir: safetyDir,
            deviceName: deviceName,
          );
          final resolvedPrefsSig = controller.syncablePrefsSignature;
          localApplied = true;
          _lastAutoBackupFingerprint = null;

          // P0-2: Immediately anchor sync_base & lastRemoteRev to remote@latestRev
          // before uploading so offline/500/409 errors never lose the common ancestor
          // or resurrect deleted items.
          final stillSameBeforeUpload = _isSameActiveServer(
            controller,
            baseUrl,
          );
          if (stillSameBeforeUpload) {
            _saveSyncBase(controller, latestRev, raw: remoteRaw);
            if (latestRev > 0) {
              _remoteHeadRev = latestRev;
            }
            final freshCfg = loadConfig(controller);
            final hasRemoteFp = resolved.remoteFingerprint.isNotEmpty;
            final remotePrefsSig = _prefsSignatureFromBackupRaw(remoteRaw);
            final nextExtra = Map<String, dynamic>.from(freshCfg.rawExtra);
            if (hasRemoteFp) {
              nextExtra[_syncedFingerprintKey] = resolved.remoteFingerprint;
              if (remotePrefsSig.isNotEmpty) {
                nextExtra[_syncedPrefsSigKey] = remotePrefsSig;
              } else {
                nextExtra.remove(_syncedPrefsSigKey);
              }
            }
            saveConfig(
              controller,
              freshCfg.copyWith(lastRemoteRev: latestRev, rawExtra: nextExtra),
              clearSyncedFingerprint: !hasRemoteFp,
            );
          } else {
            _saveSyncBase(controller, 0);
            saveConfig(
              controller,
              loadConfig(controller),
              clearSyncedFingerprint: true,
            );
          }
          _pendingConflict = null;
          _conflictBannerDismissed = false;
          if (!stillSameBeforeUpload) {
            await refreshLocalSnapshots(controller);
            return ServerSyncResult(
              outcome: ServerSyncOutcome.error,
              message: _syncCancelledMessage(controller.prefs.lang),
            );
          }

          final newRev = await uploadBackupJson(
            serverUrl: baseUrl,
            token: token,
            bodyJson: resolved.exportJson,
            expectedHeadRev: latestRev,
            lang: controller.prefs.lang,
          );
          final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
          final stillSameServer = _isSameActiveServer(controller, baseUrl);
          if (stillSameServer) {
            _saveSyncBase(controller, newRev, raw: resolved.exportJson);
            _remoteHeadRev = newRev;
            final freshCfg = loadConfig(controller);
            saveConfig(
              controller,
              freshCfg.copyWith(
                lastRemoteRev: newRev,
                lastRemoteBackupTs: nowSec,
                rawExtra: {
                  ...freshCfg.rawExtra,
                  _syncedFingerprintKey: resolved.fingerprint,
                  _syncedPrefsSigKey: resolvedPrefsSig,
                },
              ),
            );
          } else {
            _saveSyncBase(controller, 0);
            saveConfig(
              controller,
              loadConfig(controller),
              clearSyncedFingerprint: true,
            );
          }
          _pendingConflict = null;
          _conflictBannerDismissed = false;
          await refreshLocalSnapshots(controller);
          if (!stillSameServer) {
            return ServerSyncResult(
              outcome: ServerSyncOutcome.error,
              message: _syncCancelledMessage(controller.prefs.lang),
            );
          }
          _lastAutoSyncUpToDateMs = 0;
          final afterLang = controller.prefs.lang;
          final msg = afterLang == AppLang.ja
              ? '自動統合して同期しました (#$newRev)'
              : '已自动合并并同步 (#$newRev)';
          _statusMessage = silent ? null : msg;
          return ServerSyncResult(
            outcome: ServerSyncOutcome.pushed,
            rev: newRev,
            message: silent ? null : msg,
          );
        } on _HeadConflictException catch (hc) {
          if (localApplied) {
            try {
              await refreshLocalSnapshots(controller);
            } catch (_) {}
          }
          if (!_isSameActiveServer(controller, baseUrl)) {
            return ServerSyncResult(
              outcome: ServerSyncOutcome.error,
              message: _syncCancelledMessage(controller.prefs.lang),
            );
          }
          return _buildConflictFromHeadConflict(
            controller: controller,
            baseUrl: baseUrl,
            token: token,
            hintedRemoteRev: hc.remoteHeadRev,
            lang: controller.prefs.lang,
            silent: silent,
            allowAutoMerge: false,
          );
        } catch (e) {
          if (localApplied) {
            try {
              await refreshLocalSnapshots(controller);
            } catch (_) {}
          }
          rethrow;
        }
      }
    }

    if (!_isSameActiveServer(controller, baseUrl)) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _syncCancelledMessage(lang),
      );
    }
    if (latestRev > 0) {
      _remoteHeadRev = latestRev;
    }
    final conflict = ServerSyncConflict(
      remoteRev: latestRev,
      remoteRaw: remoteRaw,
      remoteInfo: remoteInfo,
      diff: diff,
      localEventsRev: controller.eventsRev,
      localTodosRev: controller.todosRev,
    );
    _pendingConflict = conflict;
    _conflictBannerDismissed = false;
    if (diff.remoteRolledBack) {
      _statusMessage = lang == AppLang.ja
          ? 'サーバー版が端末より古くなっています (#$latestRev < #${liveCfg.lastRemoteRev})'
          : '检测到云端版本低于本机已同步版本 (#$latestRev < #${liveCfg.lastRemoteRev})';
    } else if (fromHeadConflict) {
      _statusMessage = lang == AppLang.ja
          ? 'サーバーに新しいバージョンが追加されました (#$latestRev)'
          : '检测到云端刚有新版本写入 (#$latestRev)';
    } else {
      _statusMessage = lang == AppLang.ja
          ? 'サーバーと端末の双方に変更があります (#$latestRev)'
          : '检测到云端与本机均有更新 (#$latestRev)';
    }
    return ServerSyncResult(
      outcome: ServerSyncOutcome.conflict,
      rev: latestRev,
      message: _statusMessage,
      conflict: conflict,
    );
  }

  Future<ServerSyncResult> _buildConflictFromHeadConflict({
    required Day0Controller controller,
    required String baseUrl,
    required String token,
    required int hintedRemoteRev,
    required AppLang lang,
    bool silent = false,
    bool allowAutoMerge = false,
  }) async {
    final bridge = controller.bridge;
    if (bridge == null) {
      final msg = lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化';
      _errorMessage = msg;
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }
    if (!_isSameActiveServer(controller, baseUrl)) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _syncCancelledMessage(lang),
      );
    }
    var latestRev = hintedRemoteRev;
    if (latestRev <= 0) {
      latestRev = await _fetchServerHeadRev(
        serverUrl: baseUrl,
        token: token,
        lang: lang,
      );
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }
    }
    final remoteRaw = await downloadLatestBackupJson(
      serverUrl: baseUrl,
      token: token,
      lang: lang,
    );
    if (!_isSameActiveServer(controller, baseUrl)) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _syncCancelledMessage(lang),
      );
    }
    final remoteInfo = bridge.backupInspect(remoteRaw);
    final latestLocalFp = bridge.backupFingerprint();
    if (latestRev > 0) {
      _remoteHeadRev = latestRev;
    }
    return _resolveDivergenceOrConflict(
      controller: controller,
      baseUrl: baseUrl,
      token: token,
      latestRev: latestRev,
      remoteRaw: remoteRaw,
      remoteInfo: remoteInfo,
      latestLocalFp: latestLocalFp,
      lang: lang,
      silent: silent,
      allowAutoMerge: allowAutoMerge,
      fromHeadConflict: true,
    );
  }

  Future<({bool ok, int headRev, String message})> testServerConnection({
    required String serverUrl,
    required String token,
    required AppLang lang,
  }) async {
    try {
      final headRev = await _fetchServerHeadRev(
        serverUrl: serverUrl,
        token: token,
        lang: lang,
      );
      final msg = lang == AppLang.ja
          ? '接続成功（サーバー版 #$headRev）'
          : '连接成功（云端版本 #$headRev）';
      return (ok: true, headRev: headRev, message: msg);
    } catch (e) {
      return (ok: false, headRev: 0, message: formatError(e, lang));
    }
  }

  Future<ServerSyncResult> syncWithServer(Day0Controller controller) =>
      _syncWithServer(controller, silent: false);

  Future<ServerSyncResult> _syncWithServer(
    Day0Controller controller, {
    required bool silent,
  }) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _busyMessage(lang),
      );
    }
    final bridge = controller.bridge;
    if (bridge == null) {
      final msg = lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    final cfg = loadConfig(controller);
    if (!cfg.hasValidServer) {
      final msg = lang == AppLang.ja
          ? 'サーバー同期を有効にし、URL とトークンを入力してください'
          : '请先启用并填写有效的服务器地址和访问令牌';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    final baseUrl = cfg.normalizedServerUrl;
    final token = cfg.serverToken.trim();
    try {
      final deviceName = _effectiveDeviceName(cfg);
      final remoteHeadRev = await _fetchServerHeadRev(
        serverUrl: baseUrl,
        token: token,
        lang: lang,
      );
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }
      _remoteHeadRev = remoteHeadRev;
      final localFp = bridge.backupFingerprint();
      final syncedFp = _readSyncedFingerprint(cfg, controller);
      final curPrefsSig = controller.syncablePrefsSignature;
      final syncedPrefsSig = _readSyncedPrefsSig(cfg, controller);
      final legacyPrefsDirty =
          syncedPrefsSig.isEmpty &&
          (controller.prefsRev > 0 ||
              (cfg.lastRemoteBackupTs > 0 &&
                  cfg.lastLocalEditTs > cfg.lastRemoteBackupTs));
      final prefsDirty =
          legacyPrefsDirty ||
          (syncedPrefsSig.isNotEmpty && curPrefsSig != syncedPrefsSig);
      final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;

      if (remoteHeadRev == 0) {
        final exportedPrefsSig = controller.syncablePrefsSignature;
        final exported = bridge.backupExport(deviceName: deviceName);
        final newRev = await uploadBackupJson(
          serverUrl: baseUrl,
          token: token,
          bodyJson: exported.json,
          expectedHeadRev: remoteHeadRev,
          lang: lang,
        );
        if (!_isSameActiveServer(controller, baseUrl)) {
          return ServerSyncResult(
            outcome: ServerSyncOutcome.error,
            message: _syncCancelledMessage(lang),
          );
        }
        _saveSyncBase(controller, newRev, raw: exported.json);
        _remoteHeadRev = newRev;
        final freshCfg = loadConfig(controller);
        saveConfig(
          controller,
          freshCfg.copyWith(
            lastRemoteRev: newRev,
            lastRemoteBackupTs: nowSec,
            rawExtra: {
              ...freshCfg.rawExtra,
              _syncedFingerprintKey: localFp,
              _syncedPrefsSigKey: exportedPrefsSig,
            },
          ),
        );
        _lastAutoSyncUpToDateMs = 0;
        _pendingConflict = null;
        _conflictBannerDismissed = false;
        final pushedMsg = lang == AppLang.ja
            ? 'サーバーへアップロードしました (#$newRev)'
            : '已上传至云端 (#$newRev)';
        _statusMessage = silent ? null : pushedMsg;
        return ServerSyncResult(
          outcome: ServerSyncOutcome.pushed,
          rev: newRev,
          message: pushedMsg,
        );
      }

      if (remoteHeadRev == cfg.lastRemoteRev) {
        if (syncedFp.isEmpty || localFp != syncedFp || prefsDirty) {
          final exportedPrefsSig = controller.syncablePrefsSignature;
          final exported = bridge.backupExport(deviceName: deviceName);
          final newRev = await uploadBackupJson(
            serverUrl: baseUrl,
            token: token,
            bodyJson: exported.json,
            expectedHeadRev: remoteHeadRev,
            lang: lang,
          );
          if (!_isSameActiveServer(controller, baseUrl)) {
            return ServerSyncResult(
              outcome: ServerSyncOutcome.error,
              message: _syncCancelledMessage(lang),
            );
          }
          _saveSyncBase(controller, newRev, raw: exported.json);
          _remoteHeadRev = newRev;
          final freshCfg = loadConfig(controller);
          saveConfig(
            controller,
            freshCfg.copyWith(
              lastRemoteRev: newRev,
              lastRemoteBackupTs: nowSec,
              rawExtra: {
                ...freshCfg.rawExtra,
                _syncedFingerprintKey: localFp,
                _syncedPrefsSigKey: exportedPrefsSig,
              },
            ),
          );
          _lastAutoSyncUpToDateMs = 0;
          _pendingConflict = null;
          _conflictBannerDismissed = false;
          final pushedMsg = lang == AppLang.ja
              ? '変更をサーバーへ同期しました (#$newRev)'
              : '已同步更改至云端 (#$newRev)';
          _statusMessage = silent ? null : pushedMsg;
          return ServerSyncResult(
            outcome: ServerSyncOutcome.pushed,
            rev: newRev,
            message: pushedMsg,
          );
        }

        // P1-3: Backfill local 3-way sync base if not yet persisted for this rev.
        if (remoteHeadRev > 0 &&
            _savedSyncBaseRev != remoteHeadRev &&
            bridge.backupFingerprint() == localFp) {
          _saveSyncBase(controller, remoteHeadRev);
        }
        if (syncedPrefsSig.isEmpty &&
            controller.syncablePrefsSignature == curPrefsSig) {
          final freshCfg = loadConfig(controller);
          saveConfig(
            controller,
            freshCfg.copyWith(
              rawExtra: {
                ...freshCfg.rawExtra,
                _syncedPrefsSigKey: curPrefsSig,
              },
            ),
          );
        }
        _pendingConflict = null;
        _conflictBannerDismissed = false;
        final upToDateMsg = lang == AppLang.ja
            ? '最新の状態です (#$remoteHeadRev)'
            : '已是最新 (#$remoteHeadRev)';
        _statusMessage = silent ? null : upToDateMsg;
        return ServerSyncResult(
          outcome: ServerSyncOutcome.upToDate,
          rev: remoteHeadRev,
          message: upToDateMsg,
        );
      }

      final remoteRaw = await downloadLatestBackupJson(
        serverUrl: baseUrl,
        token: token,
        lang: lang,
      );
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }
      final remoteInfo = bridge.backupInspect(remoteRaw);
      final latestLocalFp = bridge.backupFingerprint();
      final latestPrefsSig = controller.syncablePrefsSignature;
      final latestLegacyPrefsDirty =
          syncedPrefsSig.isEmpty &&
          (controller.prefsRev > 0 ||
              (cfg.lastRemoteBackupTs > 0 &&
                  cfg.lastLocalEditTs > cfg.lastRemoteBackupTs));
      final latestPrefsDirty =
          latestLegacyPrefsDirty ||
          (syncedPrefsSig.isNotEmpty && latestPrefsSig != syncedPrefsSig);
      final localUnchanged =
          syncedFp.isNotEmpty &&
          latestLocalFp == syncedFp &&
          !latestPrefsDirty;
      final localEmpty = controller.events.isEmpty && controller.todos.isEmpty;
      final initialEmptyPull =
          localEmpty && cfg.lastRemoteRev == 0 && syncedFp.isEmpty;
      final remoteRolledBack =
          remoteHeadRev > 0 &&
          cfg.lastRemoteRev > 0 &&
          remoteHeadRev < cfg.lastRemoteRev;

      if (!remoteRolledBack && (localUnchanged || initialEmptyPull)) {
        String? safetyDir;
        if (!initialEmptyPull) {
          safetyDir = await resolveBackupsDir(cfg);
        }
        if (!_isSameActiveServer(controller, baseUrl)) {
          return ServerSyncResult(
            outcome: ServerSyncOutcome.error,
            message: _syncCancelledMessage(lang),
          );
        }
        // P2-8: Guard against user edits arriving while awaiting resolveBackupsDir.
        final postAwaitFp = bridge.backupFingerprint();
        final postAwaitPrefsSig = controller.syncablePrefsSignature;
        if (postAwaitFp != latestLocalFp ||
            postAwaitPrefsSig != latestPrefsSig) {
          return await _resolveDivergenceOrConflict(
            controller: controller,
            baseUrl: baseUrl,
            token: token,
            latestRev: remoteHeadRev,
            remoteRaw: remoteRaw,
            remoteInfo: remoteInfo,
            latestLocalFp: postAwaitFp,
            lang: lang,
            silent: silent,
            allowAutoMerge: true,
          );
        }
        controller.backupRestore(
          raw: remoteRaw,
          mode: RestoreMode.replace,
          safetyBackupDir: safetyDir,
          deviceName: deviceName,
        );
        _lastAutoBackupFingerprint = null;
        final newLocalFp = bridge.backupFingerprint();
        final newPrefsSig = controller.syncablePrefsSignature;
        if (_isSameActiveServer(controller, baseUrl)) {
          _saveSyncBase(controller, remoteHeadRev, raw: remoteRaw);
          final freshCfg = loadConfig(controller);
          saveConfig(
            controller,
            freshCfg.copyWith(
              lastRemoteRev: remoteHeadRev,
              lastRemoteBackupTs: nowSec,
              rawExtra: {
                ...freshCfg.rawExtra,
                _syncedFingerprintKey: newLocalFp,
                _syncedPrefsSigKey: newPrefsSig,
              },
            ),
          );
        } else {
          _saveSyncBase(controller, 0);
        }
        if (!initialEmptyPull) {
          await refreshLocalSnapshots(controller);
        }
        _lastAutoSyncUpToDateMs = 0;
        _pendingConflict = null;
        _conflictBannerDismissed = false;
        final afterLang = controller.prefs.lang;
        final pulledMsg = afterLang == AppLang.ja
            ? 'サーバーから同期しました (#$remoteHeadRev)'
            : '已从云端同步 (#$remoteHeadRev)';
        _statusMessage = silent ? null : pulledMsg;
        return ServerSyncResult(
          outcome: ServerSyncOutcome.pulled,
          rev: remoteHeadRev,
          message: pulledMsg,
        );
      }

      return await _resolveDivergenceOrConflict(
        controller: controller,
        baseUrl: baseUrl,
        token: token,
        latestRev: remoteHeadRev,
        remoteRaw: remoteRaw,
        remoteInfo: remoteInfo,
        latestLocalFp: latestLocalFp,
        lang: lang,
        silent: silent,
        allowAutoMerge: true,
      );
    } on _HeadConflictException catch (hc) {
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }
      try {
        return await _buildConflictFromHeadConflict(
          controller: controller,
          baseUrl: baseUrl,
          token: token,
          hintedRemoteRev: hc.remoteHeadRev,
          lang: lang,
          silent: silent,
          allowAutoMerge: true,
        );
      } catch (e) {
        if (!_isSameActiveServer(controller, baseUrl)) {
          return ServerSyncResult(
            outcome: ServerSyncOutcome.error,
            message: _syncCancelledMessage(lang),
          );
        }
        _errorMessage = formatError(e, lang);
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _errorMessage,
        );
      }
    } catch (e) {
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }
      _errorMessage = formatError(e, lang);
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _errorMessage,
      );
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<ServerSyncResult> resolveConflictWithRequest(
    Day0Controller controller,
    ServerSyncConflict conflict,
    ConflictResolutionRequest req,
  ) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _busyMessage(lang),
      );
    }
    final bridge = controller.bridge;
    if (bridge == null) {
      final msg = lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    final cfg = loadConfig(controller);
    final isUseAllRemote =
        req.globalOverride == GlobalResolutionOverride.useAllRemote;
    if (!isUseAllRemote && !cfg.hasValidServer) {
      final msg = lang == AppLang.ja
          ? 'サーバー設定が無効です'
          : '服务器配置无效，请检查地址与访问令牌';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    var localRestored = false;
    final baseUrl = cfg.normalizedServerUrl;
    final token = cfg.serverToken.trim();
    try {
      final safetyDir = await resolveBackupsDir(cfg);
      if (!isUseAllRemote && !_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }

      final liveCfg = loadConfig(controller);

      // P0-1: Recompute live diff before applying per-item choices so newly
      // introduced local edits are surfaced for user review instead of silently
      // falling back to defaults.
      if (req.globalOverride == null) {
        final liveDiff = bridge.backupDiff(
          remoteRaw: conflict.remoteRaw,
          remoteRev: conflict.remoteRev,
          lastRemoteRev: liveCfg.lastRemoteRev,
          localEditTs: liveCfg.lastLocalEditTs,
        );
        final hasUnreviewedConflict =
            liveDiff.eventConflicts.any(
              (ev) => !req.choices.containsKey(ev.conflictId),
            ) ||
            liveDiff.todoConflicts.any(
              (td) => !req.choices.containsKey(td.conflictId),
            );
        if (hasUnreviewedConflict) {
          final updated = ServerSyncConflict(
            remoteRev: conflict.remoteRev,
            remoteRaw: conflict.remoteRaw,
            remoteInfo: conflict.remoteInfo,
            diff: liveDiff,
            localEventsRev: controller.eventsRev,
            localTodosRev: controller.todosRev,
          );
          _pendingConflict = updated;
          _conflictBannerDismissed = false;
          _safeNotify();
          return ServerSyncResult(
            outcome: ServerSyncOutcome.conflict,
            rev: conflict.remoteRev,
            conflict: updated,
          );
        }
      }

      final deviceName = _effectiveDeviceName(liveCfg);
      final resolved = controller.backupResolveConflict(
        remoteRaw: conflict.remoteRaw,
        remoteRev: conflict.remoteRev,
        lastRemoteRev: liveCfg.lastRemoteRev,
        localEditTs: liveCfg.lastLocalEditTs,
        resolution: req,
        safetyBackupDir: safetyDir,
        deviceName: deviceName,
      );
      final resolvedPrefsSig = controller.syncablePrefsSignature;
      localRestored = true;
      _lastAutoBackupFingerprint = null;

      if (isUseAllRemote) {
        final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
        if (_isSameActiveServer(controller, baseUrl)) {
          _saveSyncBase(
            controller,
            conflict.remoteRev,
            raw: conflict.remoteRaw,
          );
          final freshCfg = loadConfig(controller);
          saveConfig(
            controller,
            freshCfg.copyWith(
              lastRemoteRev: conflict.remoteRev,
              lastRemoteBackupTs: nowSec,
              rawExtra: {
                ...freshCfg.rawExtra,
                _syncedFingerprintKey: resolved.fingerprint,
                _syncedPrefsSigKey: resolvedPrefsSig,
              },
            ),
          );
          if (conflict.remoteRev > 0) {
            _remoteHeadRev = conflict.remoteRev;
          }
        } else {
          _saveSyncBase(controller, 0);
          saveConfig(
            controller,
            loadConfig(controller),
            clearSyncedFingerprint: true,
          );
        }
        _pendingConflict = null;
        _conflictBannerDismissed = false;
        _lastAutoSyncUpToDateMs = 0;
        await refreshLocalSnapshots(controller);
        final afterLang = controller.prefs.lang;
        _statusMessage = afterLang == AppLang.ja
            ? 'サーバーのデータを適用しました (#${conflict.remoteRev})'
            : '已采用云端快照 (#${conflict.remoteRev})';
        return ServerSyncResult(
          outcome: ServerSyncOutcome.pulled,
          rev: conflict.remoteRev,
          message: _statusMessage,
        );
      }

      // P0-2: Immediately anchor sync_base & lastRemoteRev to remote@remoteRev
      // before uploading so offline/500/409 failures never lose the common
      // ancestor or resurrect deleted items.
      final stillSameBeforeUpload = _isSameActiveServer(controller, baseUrl);
      if (stillSameBeforeUpload) {
        _saveSyncBase(
          controller,
          conflict.remoteRev,
          raw: conflict.remoteRaw,
        );
        if (conflict.remoteRev > 0) {
          _remoteHeadRev = conflict.remoteRev;
        }
        final freshCfg = loadConfig(controller);
        final hasRemoteFp = resolved.remoteFingerprint.isNotEmpty;
        final remotePrefsSig = _prefsSignatureFromBackupRaw(conflict.remoteRaw);
        final nextExtra = Map<String, dynamic>.from(freshCfg.rawExtra);
        if (hasRemoteFp) {
          nextExtra[_syncedFingerprintKey] = resolved.remoteFingerprint;
          if (remotePrefsSig.isNotEmpty) {
            nextExtra[_syncedPrefsSigKey] = remotePrefsSig;
          } else {
            nextExtra.remove(_syncedPrefsSigKey);
          }
        }
        saveConfig(
          controller,
          freshCfg.copyWith(
            lastRemoteRev: conflict.remoteRev,
            rawExtra: nextExtra,
          ),
          clearSyncedFingerprint: !hasRemoteFp,
        );
      } else {
        _saveSyncBase(controller, 0);
        saveConfig(
          controller,
          loadConfig(controller),
          clearSyncedFingerprint: true,
        );
      }
      _pendingConflict = null;
      _conflictBannerDismissed = false;
      if (!stillSameBeforeUpload) {
        await refreshLocalSnapshots(controller);
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }

      final newRev = await uploadBackupJson(
        serverUrl: baseUrl,
        token: token,
        bodyJson: resolved.exportJson,
        expectedHeadRev: conflict.remoteRev,
        lang: controller.prefs.lang,
      );
      final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
      final stillSameServer = _isSameActiveServer(controller, baseUrl);
      if (stillSameServer) {
        _saveSyncBase(controller, newRev, raw: resolved.exportJson);
        _remoteHeadRev = newRev;
        final freshCfg = loadConfig(controller);
        saveConfig(
          controller,
          freshCfg.copyWith(
            lastRemoteRev: newRev,
            lastRemoteBackupTs: nowSec,
            rawExtra: {
              ...freshCfg.rawExtra,
              _syncedFingerprintKey: resolved.fingerprint,
              _syncedPrefsSigKey: resolvedPrefsSig,
            },
          ),
        );
      } else {
        _saveSyncBase(controller, 0);
        saveConfig(
          controller,
          loadConfig(controller),
          clearSyncedFingerprint: true,
        );
      }
      _pendingConflict = null;
      _conflictBannerDismissed = false;
      await refreshLocalSnapshots(controller);
      if (!stillSameServer) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }
      _lastAutoSyncUpToDateMs = 0;
      final afterLang = controller.prefs.lang;
      _statusMessage = afterLang == AppLang.ja
          ? '競合を解決して同期しました (#$newRev)'
          : '冲突已解决并同步 (#$newRev)';
      return ServerSyncResult(
        outcome: ServerSyncOutcome.pushed,
        rev: newRev,
        message: _statusMessage,
      );
    } on _HeadConflictException catch (hc) {
      if (localRestored) {
        try {
          await refreshLocalSnapshots(controller);
        } catch (_) {}
      }
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }
      try {
        return await _buildConflictFromHeadConflict(
          controller: controller,
          baseUrl: baseUrl,
          token: token,
          hintedRemoteRev: hc.remoteHeadRev,
          lang: controller.prefs.lang,
          allowAutoMerge: false,
        );
      } catch (e) {
        if (!_isSameActiveServer(controller, baseUrl)) {
          return ServerSyncResult(
            outcome: ServerSyncOutcome.error,
            message: _syncCancelledMessage(controller.prefs.lang),
          );
        }
        _errorMessage = formatError(e, controller.prefs.lang);
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _errorMessage,
        );
      }
    } catch (e) {
      if (localRestored) {
        try {
          await refreshLocalSnapshots(controller);
        } catch (_) {}
      }
      if (!isUseAllRemote && !_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }
      _errorMessage = formatError(e, controller.prefs.lang);
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _errorMessage,
      );
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<ServerSyncResult> resolveConflictMergeAndPush(
    Day0Controller controller,
    ServerSyncConflict conflict,
  ) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _busyMessage(lang),
      );
    }
    final bridge = controller.bridge;
    if (bridge == null) {
      final msg = lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    final cfg = loadConfig(controller);
    if (!cfg.hasValidServer) {
      final msg = lang == AppLang.ja
          ? 'サーバー設定が無効です'
          : '服务器配置无效，请检查地址与访问令牌';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    var localRestored = false;
    final baseUrl = cfg.normalizedServerUrl;
    final token = cfg.serverToken.trim();
    try {
      final safetyDir = await resolveBackupsDir(cfg);
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }
      final deviceName = _effectiveDeviceName(cfg);
      controller.backupRestore(
        raw: conflict.remoteRaw,
        mode: RestoreMode.merge,
        safetyBackupDir: safetyDir,
        deviceName: deviceName,
      );
      localRestored = true;
      _lastAutoBackupFingerprint = null;
      final mergedPrefsSig = controller.syncablePrefsSignature;
      final exported = bridge.backupExport(deviceName: deviceName);
      final mergedFp = bridge.backupFingerprint();

      // Anchor sync_base & lastRemoteRev to remote@remoteRev before uploading
      // so offline/500/409 errors never wipe the 3-way common ancestor.
      final stillSameBeforeUpload = _isSameActiveServer(controller, baseUrl);
      if (stillSameBeforeUpload) {
        _saveSyncBase(
          controller,
          conflict.remoteRev,
          raw: conflict.remoteRaw,
        );
        if (conflict.remoteRev > 0) {
          _remoteHeadRev = conflict.remoteRev;
        }
        final freshCfg = loadConfig(controller);
        saveConfig(
          controller,
          freshCfg.copyWith(lastRemoteRev: conflict.remoteRev),
          clearSyncedFingerprint: true,
        );
      } else {
        _saveSyncBase(controller, 0);
        saveConfig(
          controller,
          loadConfig(controller),
          clearSyncedFingerprint: true,
        );
      }
      _pendingConflict = null;
      _conflictBannerDismissed = false;
      if (!stillSameBeforeUpload) {
        await refreshLocalSnapshots(controller);
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }

      final newRev = await uploadBackupJson(
        serverUrl: baseUrl,
        token: token,
        bodyJson: exported.json,
        expectedHeadRev: conflict.remoteRev,
        lang: controller.prefs.lang,
      );
      final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
      final stillSameServer = _isSameActiveServer(controller, baseUrl);
      if (stillSameServer) {
        _saveSyncBase(controller, newRev, raw: exported.json);
        _remoteHeadRev = newRev;
        final freshCfg = loadConfig(controller);
        saveConfig(
          controller,
          freshCfg.copyWith(
            lastRemoteRev: newRev,
            lastRemoteBackupTs: nowSec,
            rawExtra: {
              ...freshCfg.rawExtra,
              _syncedFingerprintKey: mergedFp,
              _syncedPrefsSigKey: mergedPrefsSig,
            },
          ),
        );
      } else {
        _saveSyncBase(controller, 0);
        saveConfig(
          controller,
          loadConfig(controller),
          clearSyncedFingerprint: true,
        );
      }
      _pendingConflict = null;
      _conflictBannerDismissed = false;
      await refreshLocalSnapshots(controller);
      if (!stillSameServer) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }
      _lastAutoSyncUpToDateMs = 0;
      final afterLang = controller.prefs.lang;
      _statusMessage = afterLang == AppLang.ja
          ? '統合してサーバーへアップロードしました (#$newRev)'
          : '已合并并上传至云端 (#$newRev)';
      return ServerSyncResult(
        outcome: ServerSyncOutcome.pushed,
        rev: newRev,
        message: _statusMessage,
      );
    } on _HeadConflictException catch (hc) {
      if (localRestored) {
        try {
          await refreshLocalSnapshots(controller);
        } catch (_) {}
      }
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }
      try {
        return await _buildConflictFromHeadConflict(
          controller: controller,
          baseUrl: baseUrl,
          token: token,
          hintedRemoteRev: hc.remoteHeadRev,
          lang: controller.prefs.lang,
        );
      } catch (e) {
        if (!_isSameActiveServer(controller, baseUrl)) {
          return ServerSyncResult(
            outcome: ServerSyncOutcome.error,
            message: _syncCancelledMessage(controller.prefs.lang),
          );
        }
        _errorMessage = formatError(e, controller.prefs.lang);
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _errorMessage,
        );
      }
    } catch (e) {
      if (localRestored) {
        try {
          await refreshLocalSnapshots(controller);
        } catch (_) {}
      }
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(controller.prefs.lang),
        );
      }
      _errorMessage = formatError(e, controller.prefs.lang);
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _errorMessage,
      );
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<ServerSyncResult> resolveConflictUseServer(
    Day0Controller controller,
    ServerSyncConflict conflict,
  ) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _busyMessage(lang),
      );
    }
    final bridge = controller.bridge;
    if (bridge == null) {
      final msg = lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    var localRestored = false;
    try {
      final cfg = loadConfig(controller);
      final baseUrl = cfg.normalizedServerUrl;
      final safetyDir = await resolveBackupsDir(cfg);
      final deviceName = _effectiveDeviceName(cfg);
      controller.backupRestore(
        raw: conflict.remoteRaw,
        mode: RestoreMode.replace,
        safetyBackupDir: safetyDir,
        deviceName: deviceName,
      );
      localRestored = true;
      _lastAutoBackupFingerprint = null;
      final newFp = bridge.backupFingerprint();
      final newPrefsSig = controller.syncablePrefsSignature;
      final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
      if (_isSameActiveServer(controller, baseUrl)) {
        _saveSyncBase(controller, conflict.remoteRev, raw: conflict.remoteRaw);
        final freshCfg = loadConfig(controller);
        saveConfig(
          controller,
          freshCfg.copyWith(
            lastRemoteRev: conflict.remoteRev,
            lastRemoteBackupTs: nowSec,
            rawExtra: {
              ...freshCfg.rawExtra,
              _syncedFingerprintKey: newFp,
              _syncedPrefsSigKey: newPrefsSig,
            },
          ),
        );
        if (conflict.remoteRev > 0) {
          _remoteHeadRev = conflict.remoteRev;
        }
      } else {
        _saveSyncBase(controller, 0);
        saveConfig(
          controller,
          loadConfig(controller),
          clearSyncedFingerprint: true,
        );
      }
      _pendingConflict = null;
      _conflictBannerDismissed = false;
      _lastAutoSyncUpToDateMs = 0;
      await refreshLocalSnapshots(controller);
      final afterLang = controller.prefs.lang;
      _statusMessage = afterLang == AppLang.ja
          ? 'サーバーのデータを適用しました (#${conflict.remoteRev})'
          : '已采用云端快照 (#${conflict.remoteRev})';
      return ServerSyncResult(
        outcome: ServerSyncOutcome.pulled,
        rev: conflict.remoteRev,
        message: _statusMessage,
      );
    } catch (e) {
      if (localRestored) {
        try {
          await refreshLocalSnapshots(controller);
        } catch (_) {}
      }
      _errorMessage = formatError(e, controller.prefs.lang);
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _errorMessage,
      );
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<ServerSyncResult> resolveConflictOverwriteServer(
    Day0Controller controller, {
    int? expectedHeadRev,
  }) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _busyMessage(lang),
      );
    }
    final bridge = controller.bridge;
    if (bridge == null) {
      final msg = lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    final cfg = loadConfig(controller);
    if (!cfg.hasValidServer) {
      final msg = lang == AppLang.ja
          ? 'サーバー設定が無効です'
          : '服务器配置无效，请检查地址与访问令牌';
      _errorMessage = msg;
      _safeNotify();
      return ServerSyncResult(outcome: ServerSyncOutcome.error, message: msg);
    }

    final effectiveExpectedRev = expectedHeadRev ?? _pendingConflict?.remoteRev;

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    final baseUrl = cfg.normalizedServerUrl;
    final token = cfg.serverToken.trim();
    try {
      final deviceName = _effectiveDeviceName(cfg);
      final curPrefsSig = controller.syncablePrefsSignature;
      final exported = bridge.backupExport(deviceName: deviceName);
      final curFp = bridge.backupFingerprint();
      final newRev = await uploadBackupJson(
        serverUrl: baseUrl,
        token: token,
        bodyJson: exported.json,
        expectedHeadRev: effectiveExpectedRev,
        lang: lang,
      );
      final nowSec = DateTime.now().toUtc().millisecondsSinceEpoch ~/ 1000;
      if (!_isSameActiveServer(controller, baseUrl)) {
        _pendingConflict = null;
        _conflictBannerDismissed = false;
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }
      _saveSyncBase(controller, newRev, raw: exported.json);
      _remoteHeadRev = newRev;
      final freshCfg = loadConfig(controller);
      saveConfig(
        controller,
        freshCfg.copyWith(
          lastRemoteRev: newRev,
          lastRemoteBackupTs: nowSec,
          rawExtra: {
            ...freshCfg.rawExtra,
            _syncedFingerprintKey: curFp,
            _syncedPrefsSigKey: curPrefsSig,
          },
        ),
      );
      _lastAutoSyncUpToDateMs = 0;
      _pendingConflict = null;
      _conflictBannerDismissed = false;
      _statusMessage = lang == AppLang.ja
          ? '端末のデータでサーバーを上書きしました (#$newRev)'
          : '已以本机数据覆盖云端 (#$newRev)';
      return ServerSyncResult(
        outcome: ServerSyncOutcome.pushed,
        rev: newRev,
        message: _statusMessage,
      );
    } on _HeadConflictException catch (hc) {
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }
      try {
        return await _buildConflictFromHeadConflict(
          controller: controller,
          baseUrl: baseUrl,
          token: token,
          hintedRemoteRev: hc.remoteHeadRev,
          lang: lang,
        );
      } catch (e) {
        if (!_isSameActiveServer(controller, baseUrl)) {
          return ServerSyncResult(
            outcome: ServerSyncOutcome.error,
            message: _syncCancelledMessage(lang),
          );
        }
        _errorMessage = formatError(e, lang);
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _errorMessage,
        );
      }
    } catch (e) {
      if (!_isSameActiveServer(controller, baseUrl)) {
        return ServerSyncResult(
          outcome: ServerSyncOutcome.error,
          message: _syncCancelledMessage(lang),
        );
      }
      _errorMessage = formatError(e, lang);
      return ServerSyncResult(
        outcome: ServerSyncOutcome.error,
        message: _errorMessage,
      );
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  static String normalizeIcsUrl(String rawUrl) {
    final trimmed = rawUrl.trim();
    final lower = trimmed.toLowerCase();
    if (lower.startsWith('webcals://')) {
      return 'https://${trimmed.substring(10)}';
    }
    if (lower.startsWith('webcal://')) {
      return 'https://${trimmed.substring(9)}';
    }
    return trimmed;
  }

  Future<({int upserted, int deleted})> syncIcsFeed(
    Day0Controller controller,
    IcsFeedConfig feed,
  ) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      throw _SyncException(_busyMessage(lang));
    }
    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();
    try {
      return await _syncIcsFeedLocked(controller, feed);
    } catch (e) {
      final formatted = formatError(e, lang);
      _errorMessage = formatted;
      throw _SyncException(formatted);
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<({int upserted, int deleted})> _syncIcsFeedLocked(
    Day0Controller controller,
    IcsFeedConfig feed,
  ) async {
    final lang = controller.prefs.lang;
    final normalizedUrl = normalizeIcsUrl(feed.url);
    final uri = Uri.tryParse(normalizedUrl);
    final scheme = uri?.scheme.toLowerCase();
    if (uri == null ||
        (scheme != 'https' && scheme != 'http') ||
        uri.host.isEmpty) {
      throw _SyncException(
        lang == AppLang.ja
            ? 'ICS 購読 URL が無効です'
            : '无效的 ICS 订阅地址（需以 https://、http:// 或 webcal:// 开头）',
      );
    }

    final body = await _fetchIcsBody(uri, lang);
    return controller.icsParseAndApply(
      raw: body,
      feedId: feed.id,
      color: feed.color,
    );
  }

  Future<({int feedsSynced, int upserted, int deleted, String? error})>
  syncAllIcsFeeds(Day0Controller controller) async {
    final lang = controller.prefs.lang;
    if (_busy) {
      return (
        feedsSynced: 0,
        upserted: 0,
        deleted: 0,
        error: _busyMessage(lang),
      );
    }
    final gcfg = loadGoogleConfig(controller);
    final enabledFeeds = gcfg.icsFeeds
        .where((f) => f.enabled && f.url.trim().isNotEmpty)
        .toList();
    if (enabledFeeds.isEmpty) {
      return (feedsSynced: 0, upserted: 0, deleted: 0, error: null);
    }

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    var feedsSynced = 0;
    var totalUpserted = 0;
    var totalDeleted = 0;
    String? firstError;

    try {
      for (final feed in enabledFeeds) {
        try {
          final res = await _syncIcsFeedLocked(controller, feed);
          feedsSynced += 1;
          totalUpserted += res.upserted;
          totalDeleted += res.deleted;
        } catch (e) {
          final label = feed.name.trim().isNotEmpty ? feed.name.trim() : feed.id;
          firstError ??= '$label: ${formatError(e, lang)}';
        }
      }
      if (firstError != null) {
        _errorMessage = firstError;
      } else {
        _statusMessage = lang == AppLang.ja
            ? '$feedsSynced 件のカレンダーを同期しました（更新 $totalUpserted 件）'
            : '已同步 $feedsSynced 个订阅源（更新 $totalUpserted 条日程）';
      }
      return (
        feedsSynced: feedsSynced,
        upserted: totalUpserted,
        deleted: totalDeleted,
        error: firstError,
      );
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  Future<bool> exportIcsFile(Day0Controller controller) async {
    if (_busy) return false;
    final bridge = controller.bridge;
    if (bridge == null) return false;
    final lang = controller.prefs.lang;

    _busy = true;
    _errorMessage = null;
    _statusMessage = null;
    _safeNotify();

    try {
      final ics = bridge.icsExport();
      final filename =
          'day0-calendar-${_formatFileTimestamp(DateTime.now())}.ics';
      final ok = await Day0PlatformChannel.exportBackupFile(
        filename: filename,
        content: ics,
        mimeType: 'text/calendar',
      );
      if (ok) {
        _statusMessage = lang == AppLang.ja
            ? 'ICS ファイルを書き出しました'
            : '已导出 .ics 日历文件';
      }
      return ok;
    } catch (e) {
      _errorMessage = formatError(e, lang);
      return false;
    } finally {
      _busy = false;
      _safeNotify();
    }
  }

  // ───────────────────────── Internal File & HTTP Helpers ─────────────────────────

  Future<List<LocalSnapshotEntry>> _scanLocalSnapshots(String dirPath) async {
    final dir = Directory(dirPath);
    if (!await dir.exists()) {
      return const [];
    }

    final entries = <LocalSnapshotEntry>[];
    await for (final entity in dir.list(followLinks: false)) {
      if (entity is! File) continue;
      final path = entity.path;
      final sepIdx = path.lastIndexOf(Platform.pathSeparator);
      final altSepIdx = path.lastIndexOf('/');
      final cut = sepIdx > altSepIdx ? sepIdx : altSepIdx;
      final filename = cut >= 0 ? path.substring(cut + 1) : path;
      if (!filename.toLowerCase().endsWith(_backupExt)) continue;

      FileStat stat;
      try {
        stat = await entity.stat();
      } catch (_) {
        continue;
      }
      final fallbackUtc = stat.modified.toUtc();
      final header = await _readSnapshotHeader(entity, fallbackUtc);
      entries.add(
        LocalSnapshotEntry(
          path: path,
          filename: filename,
          createdAtUtc: header.createdAtUtc,
          eventsCount: header.eventsCount,
          todosCount: header.todosCount,
          isSafety: filename.contains('pre-restore'),
          sizeBytes: stat.size,
        ),
      );
    }

    entries.sort((a, b) {
      final cmp = b.createdAtUtc.compareTo(a.createdAtUtc);
      return cmp != 0 ? cmp : b.filename.compareTo(a.filename);
    });
    return entries;
  }

  Future<({DateTime createdAtUtc, int eventsCount, int todosCount})>
  _readSnapshotHeader(File file, DateTime fallbackUtc) async {
    try {
      final chunks = <List<int>>[];
      var total = 0;
      await for (final chunk in file.openRead(0, _headerPeekBytes)) {
        chunks.add(chunk);
        total += chunk.length;
      }
      if (total == 0) {
        return (createdAtUtc: fallbackUtc, eventsCount: 0, todosCount: 0);
      }
      final bytes = chunks.length == 1
          ? chunks.first
          : _concatChunks(chunks, total);
      final head = utf8.decode(bytes, allowMalformed: true);
      final exportedMatch = RegExp(
        r'"exported_at"\s*:\s*"([^"]+)"',
      ).firstMatch(head);
      final parsedUtc = exportedMatch != null
          ? DateTime.tryParse(exportedMatch.group(1)!.trim())?.toUtc()
          : null;
      final eventsMatch = RegExp(
        r'"events_count"\s*:\s*(\d+)',
      ).firstMatch(head);
      final todosMatch = RegExp(r'"todos_count"\s*:\s*(\d+)').firstMatch(head);
      return (
        createdAtUtc: parsedUtc ?? fallbackUtc,
        eventsCount: eventsMatch != null
            ? (int.tryParse(eventsMatch.group(1)!) ?? 0)
            : 0,
        todosCount: todosMatch != null
            ? (int.tryParse(todosMatch.group(1)!) ?? 0)
            : 0,
      );
    } catch (_) {
      return (createdAtUtc: fallbackUtc, eventsCount: 0, todosCount: 0);
    }
  }

  Future<void> _writeFileAtomic(String targetPath, String content) async {
    final target = File(targetPath);
    final parent = target.parent;
    if (!await parent.exists()) {
      await parent.create(recursive: true);
    }

    final bytes = utf8.encode(content);
    final tmpPath =
        '${parent.path}${Platform.pathSeparator}.day0-$pid-${DateTime.now().microsecondsSinceEpoch}.tmp';
    final tmpFile = File(tmpPath);

    try {
      await tmpFile.writeAsBytes(bytes, flush: true);
      await tmpFile.rename(targetPath);
    } catch (_) {
      try {
        if (await tmpFile.exists()) {
          await tmpFile.delete();
        }
      } catch (_) {}
      await target.writeAsBytes(bytes, flush: true);
    }
  }

  String _basename(String path) {
    final sepIdx = path.lastIndexOf(Platform.pathSeparator);
    final altSepIdx = path.lastIndexOf('/');
    final cut = sepIdx > altSepIdx ? sepIdx : altSepIdx;
    return cut >= 0 ? path.substring(cut + 1) : path;
  }

  String _normalizePathForCompare(String path) {
    var s = path.replaceAll('\\', '/');
    while (s.length > 1 && s.endsWith('/')) {
      s = s.substring(0, s.length - 1);
    }
    if (Platform.isWindows) {
      s = s.toLowerCase();
    }
    return s;
  }

  bool _pathsEqual(String a, String b) =>
      _normalizePathForCompare(a) == _normalizePathForCompare(b);

  String _formatFileTimestamp(DateTime dt) {
    final y = dt.year.toString().padLeft(4, '0');
    final mo = dt.month.toString().padLeft(2, '0');
    final d = dt.day.toString().padLeft(2, '0');
    final h = dt.hour.toString().padLeft(2, '0');
    final mi = dt.minute.toString().padLeft(2, '0');
    final s = dt.second.toString().padLeft(2, '0');
    return '$y$mo$d-$h$mi$s';
  }

  String _normalizeServerBaseUrl(String serverUrl, AppLang lang) {
    final base = serverUrl.trim().replaceFirst(RegExp(r'/+$'), '');
    final uri = Uri.tryParse(base);
    final scheme = uri?.scheme.toLowerCase();
    if (base.isEmpty ||
        uri == null ||
        (scheme != 'https' && scheme != 'http') ||
        uri.host.isEmpty) {
      throw _SyncException(
        lang == AppLang.ja
            ? 'サーバーURLは https:// または http:// で始めてください'
            : '服务器地址需以 https:// 或 http:// 开头',
      );
    }
    return base;
  }

  String _requireToken(String token, AppLang lang) {
    final tok = token.trim();
    if (tok.isEmpty) {
      throw _SyncException(
        lang == AppLang.ja ? 'アクセストークンを入力してください' : '请填写访问令牌',
      );
    }
    return tok;
  }

  String _busyMessage(AppLang lang) =>
      lang == AppLang.ja ? '別の同期またはバックアップ処理を実行中です' : '正在执行其他同步或备份操作，请稍候';

  String _invalidServerResponseMessage(AppLang lang) =>
      lang == AppLang.ja ? 'サーバー応答の形式が無効です' : '服务器响应格式无效';

  Future<({int statusCode, String body})> _httpRequest({
    required String method,
    required Uri uri,
    Map<String, String> headers = const {},
    String? body,
    required Duration timeout,
    required int maxResponseBytes,
    bool allowRedirects = false,
    AppLang lang = AppLang.zh,
  }) async {
    final client = HttpClient()..connectionTimeout = _connectTimeout;
    try {
      return await () async {
        final req = await client.openUrl(method, uri);
        req.followRedirects = false;
        req.headers.set(HttpHeaders.userAgentHeader, 'Day0-Mobile/1.0');
        req.headers.set(HttpHeaders.connectionHeader, 'close');
        for (final entry in headers.entries) {
          req.headers.set(entry.key, entry.value);
        }
        if (method == 'POST' || method == 'PUT' || method == 'PATCH') {
          final bytes = body != null ? utf8.encode(body) : const <int>[];
          req.contentLength = bytes.length;
          if (bytes.isNotEmpty) {
            req.add(bytes);
          }
        }
        final resp = await req.close();
        if (!allowRedirects &&
            resp.statusCode >= 300 &&
            resp.statusCode < 400) {
          throw _SyncException(
            lang == AppLang.ja
                ? 'サーバーがリダイレクト応答 (HTTP ${resp.statusCode}) を返しました。最終 URL を設定してください'
                : '服务器返回了重定向响应 (HTTP ${resp.statusCode})，请填写最终地址',
          );
        }
        if (resp.statusCode < 200 || resp.statusCode >= 300) {
          final errBytes = await _readErrorSnippetBytes(
            resp,
            maxBytes: _maxErrorSnippetBytes,
          );
          return (
            statusCode: resp.statusCode,
            body: utf8.decode(errBytes, allowMalformed: true),
          );
        }
        final rawBytes = await _readResponseBytes(
          resp,
          maxBytes: maxResponseBytes,
        );
        return (statusCode: resp.statusCode, body: utf8.decode(rawBytes));
      }().timeout(timeout);
    } finally {
      client.close(force: true);
    }
  }

  Future<String> _fetchIcsBody(Uri initialUri, AppLang lang) async {
    final client = HttpClient()..connectionTimeout = _connectTimeout;
    try {
      return await () async {
        var currentUri = initialUri;
        for (var hop = 0; hop <= _maxRedirects; hop++) {
          final curScheme = currentUri.scheme.toLowerCase();
          if ((curScheme != 'https' && curScheme != 'http') ||
              currentUri.host.isEmpty) {
            throw _SyncException(
              lang == AppLang.ja
                  ? 'ICS 購読 URL が無効です'
                  : '无效的 ICS 订阅地址（需以 https://、http:// 或 webcal:// 开头）',
            );
          }

          final req = await client.getUrl(currentUri);
          req.followRedirects = false;
          req.headers.set(HttpHeaders.userAgentHeader, 'Day0-Mobile/1.0');
          req.headers.set(
            HttpHeaders.acceptHeader,
            'text/calendar, text/plain, */*',
          );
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
              throw _SyncException(
                lang == AppLang.ja
                    ? 'ICS リダイレクト回数が上限を超えました'
                    : 'ICS 订阅重定向次数过多',
              );
            }
            final location = resp.headers
                .value(HttpHeaders.locationHeader)
                ?.trim();
            if (location == null || location.isEmpty) {
              throw _SyncException(
                lang == AppLang.ja ? 'ICS リダイレクト先が無効です' : 'ICS 订阅重定向地址无效',
              );
            }
            final Uri nextUri;
            try {
              nextUri = currentUri.resolve(location);
            } on FormatException {
              throw _SyncException(
                lang == AppLang.ja ? 'ICS リダイレクト先が無効です' : 'ICS 订阅重定向地址无效',
              );
            }
            final nextScheme = nextUri.scheme.toLowerCase();
            if ((nextScheme != 'https' && nextScheme != 'http') ||
                nextUri.host.isEmpty) {
              throw _SyncException(
                lang == AppLang.ja
                    ? '安全でない ICS リダイレクト先が拒否されました'
                    : '已拒绝不安全的 ICS 重定向地址',
              );
            }
            if (curScheme == 'https' && nextScheme != 'https') {
              throw _SyncException(
                lang == AppLang.ja
                    ? 'HTTPS から HTTP へのリダイレクトは拒否されました'
                    : '已拒绝从 HTTPS 降级到 HTTP 的重定向',
              );
            }
            currentUri = nextUri;
            continue;
          }

          if (resp.statusCode < 200 || resp.statusCode >= 300) {
            throw _SyncException(
              lang == AppLang.ja
                  ? 'ICS の取得に失敗しました (HTTP ${resp.statusCode})'
                  : '拉取 ICS 订阅失败 (HTTP ${resp.statusCode})',
            );
          }

          final rawBytes = await _readResponseBytes(
            resp,
            maxBytes: _maxIcsResponseBytes,
          );
          return utf8.decode(rawBytes);
        }

        throw _SyncException(
          lang == AppLang.ja ? 'ICS リダイレクト回数が上限を超えました' : 'ICS 订阅重定向次数过多',
        );
      }().timeout(_icsTimeout);
    } finally {
      client.close(force: true);
    }
  }

  Future<List<int>> _readResponseBytes(
    HttpClientResponse resp, {
    required int maxBytes,
  }) async {
    final chunks = <List<int>>[];
    var total = 0;
    await for (final chunk in resp) {
      total += chunk.length;
      if (total > maxBytes) {
        throw FormatException('Response body exceeds $maxBytes bytes limit');
      }
      chunks.add(chunk);
    }
    if (chunks.isEmpty) return const [];
    if (chunks.length == 1) return chunks.first;
    return _concatChunks(chunks, total);
  }

  Future<List<int>> _readErrorSnippetBytes(
    HttpClientResponse resp, {
    required int maxBytes,
  }) async {
    final chunks = <List<int>>[];
    var total = 0;
    try {
      await for (final chunk in resp) {
        if (total >= maxBytes) break;
        final remaining = maxBytes - total;
        if (chunk.length <= remaining) {
          chunks.add(chunk);
          total += chunk.length;
        } else {
          chunks.add(chunk.sublist(0, remaining));
          total += remaining;
          break;
        }
      }
    } catch (_) {}
    if (chunks.isEmpty) return const [];
    if (chunks.length == 1) return chunks.first;
    return _concatChunks(chunks, total);
  }

  List<int> _concatChunks(List<List<int>> chunks, int total) {
    final merged = List<int>.filled(total, 0);
    var offset = 0;
    for (final chunk in chunks) {
      merged.setRange(offset, offset + chunk.length, chunk);
      offset += chunk.length;
    }
    return merged;
  }

  String _statusErrorMessage(
    int status,
    AppLang lang, {
    required bool isLatestEndpoint,
  }) {
    if (status == 401 || status == 403) {
      return lang == AppLang.ja
          ? 'アクセストークンが無効か権限がありません (HTTP $status)'
          : '访问令牌无效或无权限 (HTTP $status)';
    }
    if (status == 404) {
      if (isLatestEndpoint) {
        return lang == AppLang.ja
            ? 'サーバーに利用可能なバックアップがありません (HTTP 404)'
            : '云端暂无可用备份 (HTTP 404)';
      }
      return lang == AppLang.ja
          ? 'サーバーのエンドポイントが見つかりません (HTTP 404)'
          : '服务器接口不存在 (HTTP 404)';
    }
    if (status == 409) {
      return lang == AppLang.ja
          ? 'サーバーに新しいバージョンがあるため競合が発生しました (HTTP 409)'
          : '云端版本已更新，存在同步冲突 (HTTP 409)';
    }
    if (status == 411) {
      return lang == AppLang.ja
          ? 'サーバーがリクエスト長を要求しました (HTTP 411)'
          : '服务器拒绝分块传输，缺少 Content-Length (HTTP 411)';
    }
    if (status == 413) {
      return lang == AppLang.ja
          ? 'バックアップサイズがサーバー上限を超えています (HTTP 413)'
          : '备份体积超过服务器限制 (HTTP 413)';
    }
    if (status == 429) {
      return lang == AppLang.ja
          ? 'リクエストが多すぎます。しばらくしてから再試行してください (HTTP 429)'
          : '请求过于频繁，请稍后重试 (HTTP 429)';
    }
    if (status >= 500 && status <= 599) {
      return lang == AppLang.ja
          ? 'バックアップサーバー内部エラー (HTTP $status)'
          : '备份服务器内部错误 (HTTP $status)';
    }
    return lang == AppLang.ja
        ? 'サーバー同期に失敗しました (HTTP $status)'
        : '同步请求失败 (HTTP $status)';
  }

  String formatError(Object err, AppLang lang) => _formatError(err, lang);

  String _formatError(Object err, AppLang lang) {
    if (err is _SyncException) {
      return err.message;
    }
    if (err is _HeadConflictException) {
      return lang == AppLang.ja
          ? 'サーバーに新しいバージョン (#${err.remoteHeadRev}) があります。再同期してください'
          : '云端已有新版本 (#${err.remoteHeadRev})，请重新同步';
    }
    if (err is PlatformException) {
      return switch (err.code) {
        'TOO_LARGE' =>
          lang == AppLang.ja
              ? 'ファイルサイズが上限 (50 MB) を超えています'
              : '文件体积超过 50 MB 上限',
        'INVALID_UTF8' =>
          lang == AppLang.ja
              ? '選択したファイルは有効な UTF-8 テキストではありません'
              : '所选文件不是有效的 UTF-8 文本',
        'BUSY' => _busyMessage(lang),
        'PRESENTATION_UNAVAILABLE' =>
          lang == AppLang.ja
              ? '現在の画面状態ではシステムパネルを開けませんでした'
              : '当前页面状态无法打开系统面板，请稍后重试',
        'PERMISSION_LOST' =>
          lang == AppLang.ja
              ? 'バックアップフォルダの権限が失効しました。再選択してください'
              : '备份文件夹权限已失效，请重新选择',
        'FOLDER_WRITE_FAILED' =>
          lang == AppLang.ja
              ? '指定フォルダへのバックアップ書き出しに失敗しました'
              : '写入备份文件夹失败',
        'PICK_FOLDER_LAUNCH_FAILED' =>
          lang == AppLang.ja
              ? 'フォルダ選択画面を開けませんでした'
              : '无法打开系统文件夹选择器',
        'INVALID_URI' =>
          lang == AppLang.ja
              ? 'バックアップフォルダの URI が無効です'
              : '备份文件夹路径无效',
        'EXPORT_WRITE_FAILED' || 'EXPORT_LAUNCH_FAILED' =>
          lang == AppLang.ja ? 'バックアップファイルの書き出しに失敗しました' : '导出备份文件失败',
        'PICK_READ_FAILED' || 'PICK_LAUNCH_FAILED' =>
          lang == AppLang.ja ? 'バックアップファイルの読み込みに失敗しました' : '读取备份文件失败',
        'SHARE_WRITE_FAILED' || 'SHARE_LAUNCH_FAILED' =>
          lang == AppLang.ja ? 'バックアップファイルの共有に失敗しました' : '分享备份文件失败',
        'ACTIVITY_DESTROYED' =>
          lang == AppLang.ja
              ? '操作が中断されました。もう一度お試しください'
              : '操作已中断，请重试',
        _ =>
          lang == AppLang.ja ? 'システムファイル操作に失敗しました' : '系统文件操作失败',
      };
    }
    if (err is TimeoutException) {
      return lang == AppLang.ja
          ? 'サーバーへの接続がタイムアウトしました'
          : '连接超时，请检查网络与服务器地址';
    }
    if (err is HandshakeException) {
      return lang == AppLang.ja
          ? 'SSL/TLS 安全接続に失敗しました。証明書を確認してください'
          : 'SSL/TLS 安全连接失败，请检查服务器证书';
    }
    if (err is SocketException) {
      return lang == AppLang.ja
          ? 'サーバーに接続できません。ネットワークとURLを確認してください'
          : '无法连接到服务器，请检查网络或地址';
    }
    if (err is HttpException) {
      return lang == AppLang.ja
          ? 'ネットワーク通信エラーが発生しました'
          : '网络通信异常，请稍后重试';
    }
    if (err is FileSystemException) {
      return lang == AppLang.ja ? 'ローカルファイルの読み書きに失敗しました' : '本地文件读写失败';
    }
    if (err is FormatException) {
      final lower = err.message.toLowerCase();
      if (lower.contains('exceeds') || lower.contains('limit')) {
        return lang == AppLang.ja ? 'データサイズが上限を超えています' : '数据体积超过大小上限';
      }
      return lang == AppLang.ja
          ? 'データ形式が無効または破損しています'
          : '数据格式无效或文件已损坏';
    }
    if (err is StateError) {
      var msg = err.message.trim();
      if (msg.startsWith('day0_ffi[')) {
        final colonIdx = msg.indexOf(': ');
        if (colonIdx > 0) {
          msg = msg.substring(colonIdx + 2).trim();
        }
      }
      final lower = msg.toLowerCase();
      if (lower.contains('not initialized') || lower.contains('database')) {
        return lang == AppLang.ja ? 'データベースが初期化されていません' : '数据库尚未初始化';
      }
      if (msg.contains('SHA-256') ||
          lower.contains('checksum') ||
          msg.contains('校验失败')) {
        return lang == AppLang.ja
            ? 'バックアップの検証に失敗しました（ファイルが破損している可能性があります）'
            : '备份文件校验失败（SHA-256 不匹配，文件可能已损坏）';
      }
      if (msg.contains('不支持的备份版本') || lower.contains('schema')) {
        return lang == AppLang.ja
            ? 'サポートされていないバックアップ形式バージョンです'
            : '不支持的备份文件版本';
      }
      if (msg.contains('备份文件格式无效') ||
          lower.contains('invalid') ||
          lower.contains('json')) {
        return lang == AppLang.ja ? 'バックアップファイルの形式が無効です' : '备份文件格式无效';
      }
      if (lower.contains('ics') || lower.contains('vcalendar')) {
        return lang == AppLang.ja
            ? 'ICS カレンダーデータの解析に失敗しました'
            : 'ICS 日历数据解析失败';
      }
      return lang == AppLang.ja ? 'データ処理に失敗しました' : '本地数据处理失败';
    }
    return lang == AppLang.ja ? '操作に失敗しました。しばらくしてから再試行してください' : '操作失败，请稍后重试';
  }
}

class _SyncException implements Exception {
  final String message;
  const _SyncException(this.message);

  @override
  String toString() => message;
}

class _HeadConflictException implements Exception {
  final int remoteHeadRev;
  const _HeadConflictException(this.remoteHeadRev);
}
