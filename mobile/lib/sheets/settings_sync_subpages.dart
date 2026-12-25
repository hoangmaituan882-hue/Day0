import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../services/platform_channel.dart';
import '../services/sync_service.dart';
import '../services/weather_service.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_motion.dart';
import '../theme/day0_palette.dart';

/// 设置页内部滑入子页统一顶栏（左返回箭头 + 标题 + 可选右侧加载指示器，零二级弹窗）。
class SettingsSubpageHeader extends StatelessWidget {
  final String title;
  final Day0Palette pal;
  final VoidCallback onBack;
  final Widget? trailing;

  const SettingsSubpageHeader({
    super.key,
    required this.title,
    required this.pal,
    required this.onBack,
    this.trailing,
  });

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Row(
        children: [
          GestureDetector(
            key: const ValueKey('settings-subpage-back'),
            behavior: HitTestBehavior.opaque,
            onTap: () {
              HapticFeedback.selectionClick();
              onBack();
            },
            child: Container(
              width: 32,
              height: 32,
              alignment: Alignment.center,
              decoration: BoxDecoration(
                color: pal.bgPill,
                shape: BoxShape.circle,
              ),
              child: Icon(
                Icons.chevron_left_rounded,
                size: 21,
                color: pal.textPrimary,
              ),
            ),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Text(
              title,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 16.5,
                fontWeight: FontWeight.w700,
                color: pal.textPrimary,
              ),
            ),
          ),
          if (trailing != null) ...[
            const SizedBox(width: 8),
            trailing!,
          ],
        ],
      ),
    );
  }
}

// ───────────────────────── 1. 天气城市搜索子页 ─────────────────────────

class SettingsWeatherCitySubpage extends StatefulWidget {
  final Day0Controller controller;
  final Day0WeatherService weatherService;
  final VoidCallback onBack;

  const SettingsWeatherCitySubpage({
    super.key,
    required this.controller,
    required this.weatherService,
    required this.onBack,
  });

  @override
  State<SettingsWeatherCitySubpage> createState() =>
      _SettingsWeatherCitySubpageState();
}

class _SettingsWeatherCitySubpageState
    extends State<SettingsWeatherCitySubpage> {
  final TextEditingController _queryCtrl = TextEditingController();
  Timer? _debounce;

  @override
  void dispose() {
    _debounce?.cancel();
    _queryCtrl.dispose();
    super.dispose();
  }

  void _onQueryChanged(String value) {
    _debounce?.cancel();
    final trimmed = value.trim();
    if (trimmed.isEmpty) {
      widget.weatherService.clearCityResults();
      setState(() {});
      return;
    }
    setState(() {});
    _debounce = Timer(const Duration(milliseconds: 300), () {
      if (!mounted) return;
      widget.weatherService.searchCities(widget.controller, trimmed);
    });
  }

  void _submitSearch(String value) {
    _debounce?.cancel();
    final trimmed = value.trim();
    if (trimmed.isEmpty) {
      widget.weatherService.clearCityResults();
      return;
    }
    widget.weatherService.searchCities(widget.controller, trimmed);
  }

  void _selectCity(WeatherCity city) {
    HapticFeedback.selectionClick();
    FocusManager.instance.primaryFocus?.unfocus();
    final prefs = widget.controller.prefs;
    widget.controller.updatePrefs(
      prefs.copyWith(
        weatherCityName: city.name,
        weatherLocationKey: city.locationKey,
        weatherLat: city.latitude,
        weatherLon: city.longitude,
      ),
    );
    unawaited(
      widget.weatherService
          .refreshForecast(widget.controller, force: true)
          .catchError((_) {}),
    );
    widget.weatherService.clearCityResults();
    widget.onBack();
  }

  void _handleBack() {
    FocusManager.instance.primaryFocus?.unfocus();
    widget.weatherService.clearCityResults();
    widget.onBack();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: Listenable.merge([widget.controller, widget.weatherService]),
      builder: (context, _) {
        final prefs = widget.controller.prefs;
        final pal = Day0Palette.forTheme(prefs.darkMode, prefs.colorScheme);
        final txt = UiText(prefs.lang);
        final ws = widget.weatherService;
        final query = _queryCtrl.text.trim();

        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SettingsSubpageHeader(
              title: txt.weatherCity,
              pal: pal,
              onBack: _handleBack,
              trailing: ws.searchingCities
                  ? SizedBox(
                      width: 16,
                      height: 16,
                      child: CircularProgressIndicator(
                        strokeWidth: 2,
                        color: pal.todayBadgeBg,
                      ),
                    )
                  : null,
            ),
            // 搜索框
            Container(
              constraints: const BoxConstraints(minHeight: 40),
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
              decoration: BoxDecoration(
                color: pal.bgElevated,
                borderRadius: BorderRadius.circular(12),
                border: Border.all(
                  color: pal.border.withValues(alpha: pal.dark ? 0.7 : 0.9),
                  width: 0.7,
                ),
              ),
              child: Row(
                children: [
                  Icon(Icons.search_rounded, size: 18, color: pal.textMuted),
                  const SizedBox(width: 8),
                  Expanded(
                    child: TextField(
                      key: const ValueKey('weather-city-search-input'),
                      controller: _queryCtrl,
                      textInputAction: TextInputAction.search,
                      style: TextStyle(fontSize: 14, color: pal.textPrimary),
                      decoration: InputDecoration(
                        hintText: txt.weatherCityPlaceholder,
                        hintStyle: TextStyle(
                          fontSize: 13.5,
                          color: pal.textMuted,
                        ),
                        border: InputBorder.none,
                        isDense: true,
                        contentPadding: EdgeInsets.zero,
                      ),
                      onChanged: _onQueryChanged,
                      onSubmitted: _submitSearch,
                    ),
                  ),
                  if (query.isNotEmpty)
                    GestureDetector(
                      behavior: HitTestBehavior.opaque,
                      onTap: () {
                        _queryCtrl.clear();
                        _onQueryChanged('');
                      },
                      child: Padding(
                        padding: const EdgeInsets.only(left: 6),
                        child: Icon(
                          Icons.cancel_rounded,
                          size: 16,
                          color: pal.textMuted,
                        ),
                      ),
                    ),
                ],
              ),
            ),
            const SizedBox(height: 12),
            if (query.isNotEmpty &&
                ws.citySearchError != null &&
                ws.citySearchError!.isNotEmpty) ...[
              _InlineStatusBanner(
                text: ws.citySearchError!,
                isError: true,
                pal: pal,
              ),
              if (ws.cityResults.isNotEmpty) const SizedBox(height: 10),
            ],
            if (query.isEmpty)
              _InsetCard(
                pal: pal,
                children: [
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 14,
                      vertical: 12,
                    ),
                    child: Row(
                      children: [
                        Icon(
                          Icons.location_on_rounded,
                          size: 16,
                          color: pal.todayBadgeBg,
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: Text(
                            prefs.weatherCityName,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 14,
                              fontWeight: FontWeight.w600,
                              color: pal.textPrimary,
                            ),
                          ),
                        ),
                        Icon(
                          Icons.check_rounded,
                          size: 17,
                          color: pal.todayBadgeBg,
                        ),
                      ],
                    ),
                  ),
                ],
              )
            else if (ws.searchingCities && ws.cityResults.isEmpty)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 20),
                child: Center(
                  child: Text(
                    txt.searching,
                    style: TextStyle(fontSize: 13, color: pal.textMuted),
                  ),
                ),
              )
            else if (ws.cityResults.isNotEmpty)
              _InsetCard(
                pal: pal,
                children: [
                  for (var i = 0; i < ws.cityResults.length; i++) ...[
                    if (i > 0) _hairline(pal),
                    _buildCityRow(ws.cityResults[i], prefs, pal),
                  ],
                ],
              )
            else if (ws.citySearchError == null)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 20),
                child: Center(
                  child: Text(
                    txt.noCitiesFound,
                    style: TextStyle(fontSize: 13, color: pal.textMuted),
                  ),
                ),
              ),
          ],
        );
      },
    );
  }

  Widget _buildCityRow(WeatherCity city, AppPrefs prefs, Day0Palette pal) {
    final selected = city.locationKey == prefs.weatherLocationKey;
    final showAff =
        city.affiliation.trim().isNotEmpty &&
        city.affiliation.trim() != city.name.trim();

    return GestureDetector(
      key: ValueKey('weather-city-${city.locationKey}'),
      behavior: HitTestBehavior.opaque,
      onTap: () => _selectCity(city),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 11),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    city.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 14,
                      fontWeight: FontWeight.w600,
                      color: pal.textPrimary,
                    ),
                  ),
                  if (showAff) ...[
                    const SizedBox(height: 2),
                    Text(
                      city.affiliation,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(fontSize: 12, color: pal.textSecondary),
                    ),
                  ],
                ],
              ),
            ),
            if (selected)
              Icon(Icons.check_rounded, size: 17, color: pal.todayBadgeBg),
          ],
        ),
      ),
    );
  }
}

// ───────────────────────── 2. 备份与自托管同步子页 ─────────────────────────

class SettingsBackupSubpage extends StatefulWidget {
  final Day0Controller controller;
  final Day0SyncService syncService;
  final VoidCallback onBack;
  final VoidCallback? onScrollToTop;
  final VoidCallback? onOpenConflict;

  const SettingsBackupSubpage({
    super.key,
    required this.controller,
    required this.syncService,
    required this.onBack,
    this.onScrollToTop,
    this.onOpenConflict,
  });

  @override
  State<SettingsBackupSubpage> createState() => _SettingsBackupSubpageState();
}

class _SettingsBackupSubpageState extends State<SettingsBackupSubpage> {
  late BackupConfig _config;
  late final TextEditingController _serverUrlCtrl;
  late final TextEditingController _serverTokenCtrl;
  late final TextEditingController _deviceNameCtrl;
  bool _obscureToken = true;
  bool _configDirty = false;
  bool _hadValidServer = false;
  bool _creatingSnapshot = false;
  bool _testingServer = false;
  bool _pickingFolder = false;
  bool _sharingSnapshot = false;
  bool _snapshotsExpanded = false;
  String? _confirmDeletePath;
  bool _revisionsExpanded = false;
  bool _revisionsFetchedOnce = false;
  ({String name, String raw, BackupInspectInfo info, int? rev})?
  _pendingRestore;
  String? _localToast;
  bool _localToastError = false;

  bool get _isBusy =>
      widget.syncService.busy ||
      _creatingSnapshot ||
      _testingServer ||
      _pickingFolder ||
      _sharingSnapshot;

  @override
  void initState() {
    super.initState();
    _config = widget.syncService.loadConfig(widget.controller);
    _serverUrlCtrl = TextEditingController(text: _config.serverUrl);
    _serverTokenCtrl = TextEditingController(text: _config.serverToken);
    _deviceNameCtrl = TextEditingController(text: _config.deviceName);
    _hadValidServer = _config.hasValidServer;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      unawaited(
        widget.syncService
            .refreshLocalSnapshots(widget.controller)
            .catchError((_) => const <LocalSnapshotEntry>[]),
      );
    });
  }

  @override
  void dispose() {
    BackupConfig? pendingConfig;
    if (_configDirty) {
      _configDirty = false;
      try {
        pendingConfig = _mergedTextConfig();
      } catch (_) {}
    }
    _serverUrlCtrl.dispose();
    _serverTokenCtrl.dispose();
    _deviceNameCtrl.dispose();
    if (pendingConfig != null) {
      final configToSave = pendingConfig;
      final syncService = widget.syncService;
      final controller = widget.controller;
      Future.microtask(() {
        if (syncService.isDisposed || controller.isDisposed) return;
        try {
          syncService.saveConfig(controller, configToSave);
        } catch (_) {}
      });
    }
    super.dispose();
  }

  BackupConfig _mergedTextConfig() {
    final base = widget.controller.bridge != null
        ? widget.syncService.loadConfig(widget.controller)
        : _config;
    final name = _deviceNameCtrl.text.trim();
    return base.copyWith(
      serverUrl: _serverUrlCtrl.text.trim(),
      serverToken: _serverTokenCtrl.text.trim(),
      deviceName: name.isEmpty ? 'Day0-Mobile' : name,
    );
  }

  void _persistConfig(BackupConfig next) {
    final prev = widget.controller.bridge != null
        ? widget.syncService.loadConfig(widget.controller)
        : _config;
    final urlChanged =
        prev.normalizedServerUrl != next.normalizedServerUrl;
    _config = next;
    _configDirty = false;
    widget.syncService.saveConfig(widget.controller, next);
    if (widget.controller.bridge != null) {
      _config = widget.syncService.loadConfig(widget.controller);
    }
    _hadValidServer = _mergedTextConfig().hasValidServer;
    if (urlChanged || !next.serverEnabled) {
      _revisionsExpanded = false;
      _revisionsFetchedOnce = false;
      widget.syncService.clearRemoteRevisions();
      if (_pendingRestore?.rev != null) {
        _pendingRestore = null;
      }
    }
    if (mounted) setState(() {});
  }

  void _flushTextFields() {
    if (!_configDirty) return;
    _persistConfig(_mergedTextConfig());
  }

  void _onServerFieldChanged(String _) {
    _configDirty = true;
    final nowValid = _mergedTextConfig().hasValidServer;
    if (nowValid != _hadValidServer) {
      _hadValidServer = nowValid;
      if (mounted) setState(() {});
    }
  }

  void _showToast(String msg, {bool isError = false}) {
    if (!mounted) return;
    setState(() {
      _localToast = msg;
      _localToastError = isError;
    });
  }

  Future<void> _onPickBackupFolder() async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    _flushTextFields();
    setState(() {
      _pickingFolder = true;
      _confirmDeletePath = null;
    });
    try {
      final picked = await Day0PlatformChannel.pickBackupFolder();
      if (!mounted || picked == null) return;
      final merged = _mergedTextConfig();
      final nextExtra = Map<String, dynamic>.from(merged.rawExtra)
        ..['mobile_backup_folder_label'] = picked.label;
      widget.syncService.clearMessages();
      _localToast = null;
      _persistConfig(
        merged.copyWith(localDir: picked.uri, rawExtra: nextExtra),
      );
      unawaited(
        widget.syncService
            .refreshLocalSnapshots(widget.controller)
            .catchError((_) => const <LocalSnapshotEntry>[]),
      );
    } catch (e) {
      _showToast(
        widget.syncService.formatError(e, widget.controller.prefs.lang),
        isError: true,
      );
    } finally {
      if (mounted) {
        setState(() => _pickingFolder = false);
      }
    }
  }

  void _onResetBackupFolder() {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    final merged = _mergedTextConfig();
    final nextExtra = Map<String, dynamic>.from(merged.rawExtra)
      ..remove('mobile_backup_folder_label');
    _confirmDeletePath = null;
    _localToast = null;
    widget.syncService.clearMessages();
    _persistConfig(merged.copyWith(localDir: '', rawExtra: nextExtra));
    unawaited(
      widget.syncService
          .refreshLocalSnapshots(widget.controller)
          .catchError((_) => const <LocalSnapshotEntry>[]),
    );
  }

  Future<void> _onCreateSnapshot(UiText txt) async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    _flushTextFields();
    setState(() {
      _creatingSnapshot = true;
      _confirmDeletePath = null;
      _localToast = null;
    });
    try {
      final created = await widget.syncService.createLocalSnapshot(
        widget.controller,
      );
      if (!mounted) return;
      if (widget.controller.bridge != null) {
        _config = widget.syncService.loadConfig(widget.controller);
      }
      if (created != null && widget.syncService.errorMessage == null) {
        _showToast(txt.snapshotSaved);
      }
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    } finally {
      if (mounted) {
        setState(() => _creatingSnapshot = false);
      }
    }
  }

  Future<void> _onExportBackup(UiText txt) async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    _flushTextFields();
    if (_localToast != null || _confirmDeletePath != null) {
      setState(() {
        _localToast = null;
        _confirmDeletePath = null;
      });
    }
    try {
      final ok = await widget.syncService.exportBackupFile(widget.controller);
      if (ok) {
        _showToast(txt.exportedDone);
      }
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    }
  }

  Future<void> _onShareBackupFile(UiText txt) async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    _flushTextFields();
    if (_localToast != null || _confirmDeletePath != null) {
      setState(() {
        _localToast = null;
        _confirmDeletePath = null;
      });
    }
    try {
      await widget.syncService.shareBackupFileNow(widget.controller);
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    }
  }

  Future<void> _onPickBackup() async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    if (_localToast != null || _confirmDeletePath != null) {
      setState(() {
        _localToast = null;
        _confirmDeletePath = null;
      });
    }
    try {
      final picked = await widget.syncService.pickAndInspectBackup(
        widget.controller,
      );
      if (!mounted || picked == null) return;
      setState(() {
        _pendingRestore = (
          name: picked.name,
          raw: picked.raw,
          info: picked.info,
          rev: null,
        );
        _localToast = null;
      });
      widget.onScrollToTop?.call();
    } catch (e) {
      _showToast(
        widget.syncService.formatError(e, widget.controller.prefs.lang),
        isError: true,
      );
    }
  }

  Future<void> _onInspectSnapshot(LocalSnapshotEntry entry) async {
    if (_isBusy) return;
    if (_confirmDeletePath != null) {
      setState(() => _confirmDeletePath = null);
      return;
    }
    HapticFeedback.selectionClick();
    try {
      final raw = await widget.syncService.readLocalSnapshotRaw(entry.path);
      final BackupInspectInfo info;
      if (widget.controller.bridge != null) {
        info = widget.controller.bridge!.backupInspect(raw);
      } else {
        info = BackupInspectInfo(
          schemaVersion: 1,
          exportedAt: entry.createdAtUtc.toIso8601String(),
          deviceName: _config.deviceName,
          checksum: '',
          eventsCount: entry.eventsCount,
          todosCount: entry.todosCount,
        );
      }
      if (!mounted) return;
      setState(() {
        _pendingRestore = (
          name: entry.filename,
          raw: raw,
          info: info,
          rev: null,
        );
        _localToast = null;
      });
      widget.onScrollToTop?.call();
    } catch (e) {
      _showToast(
        widget.syncService.formatError(e, widget.controller.prefs.lang),
        isError: true,
      );
    }
  }

  Future<void> _onShareSnapshot(LocalSnapshotEntry entry) async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    setState(() {
      _sharingSnapshot = true;
      _confirmDeletePath = null;
    });
    try {
      final raw = await widget.syncService.readLocalSnapshotRaw(entry.path);
      await Day0PlatformChannel.shareBackupFile(
        filename: entry.filename,
        content: raw,
      );
    } catch (e) {
      _showToast(
        widget.syncService.formatError(e, widget.controller.prefs.lang),
        isError: true,
      );
    } finally {
      if (mounted) {
        setState(() => _sharingSnapshot = false);
      }
    }
  }

  Future<void> _onDeleteSnapshot(
    LocalSnapshotEntry entry,
    UiText txt,
  ) async {
    if (_isBusy) return;
    HapticFeedback.mediumImpact();
    setState(() {
      _confirmDeletePath = null;
      _localToast = null;
      if (_pendingRestore?.rev == null &&
          _pendingRestore?.name == entry.filename) {
        _pendingRestore = null;
      }
    });
    try {
      final deleted = await widget.syncService.deleteLocalSnapshot(
        widget.controller,
        entry,
      );
      if (!mounted) return;
      if (deleted) {
        _showToast(txt.snapshotDeleted);
      }
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    }
  }

  Future<void> _onConfirmRestore(RestoreMode mode, UiText txt) async {
    if (_isBusy) return;
    final pending = _pendingRestore;
    if (pending == null) return;
    HapticFeedback.lightImpact();
    try {
      final res = await widget.syncService.restoreBackupRaw(
        widget.controller,
        raw: pending.raw,
        mode: mode,
      );
      if (!mounted) return;
      _config = widget.syncService.loadConfig(widget.controller);
      final afterTxt = UiText(widget.controller.prefs.lang);
      setState(() {
        _pendingRestore = null;
        _localToast = afterTxt.restoredDone(
          res.restoredEvents,
          res.restoredTodos,
        );
        _localToastError = false;
      });
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    }
  }

  Future<void> _onPromoteRevision(int rev, UiText txt) async {
    if (_isBusy) return;
    final cur = widget.syncService.loadConfig(widget.controller);
    final expectedUrl = _mergedTextConfig().normalizedServerUrl;
    if (!cur.serverEnabled || cur.normalizedServerUrl != expectedUrl) {
      if (_pendingRestore?.rev != null && mounted) {
        setState(() => _pendingRestore = null);
      }
      return;
    }
    HapticFeedback.lightImpact();
    try {
      final newHead = await widget.syncService.promoteServerRevision(
        widget.controller,
        rev,
      );
      if (!mounted) return;
      final afterCur = widget.syncService.loadConfig(widget.controller);
      if (widget.controller.bridge != null) {
        _config = afterCur;
      }
      if (!afterCur.serverEnabled ||
          afterCur.normalizedServerUrl !=
              _mergedTextConfig().normalizedServerUrl ||
          afterCur.normalizedServerUrl != expectedUrl) {
        setState(() => _pendingRestore = null);
        return;
      }
      setState(() {
        _pendingRestore = null;
        _localToast = txt.promotedDone;
        _localToastError = false;
      });
      if (_revisionsExpanded &&
          (widget.syncService.remoteHeadRev != newHead ||
              !widget.syncService.remoteRevisions.any(
                (r) => r.rev == newHead,
              ))) {
        unawaited(
          widget.syncService
              .listServerRevisions(widget.controller)
              .catchError(
                (_) => (
                  headRev: newHead,
                  revisions: widget.syncService.remoteRevisions,
                ),
              ),
        );
      }
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    }
  }

  Future<void> _onPasteServerUrl(UiText txt) async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    if (_confirmDeletePath != null) {
      setState(() => _confirmDeletePath = null);
    }
    ClipboardData? data;
    try {
      data = await Clipboard.getData(Clipboard.kTextPlain);
    } catch (_) {
      return;
    }
    final raw = data?.text?.trim() ?? '';
    if (!mounted || _isBusy || raw.isEmpty) return;
    if (raw.toLowerCase().startsWith('day0://')) {
      final uri = Uri.tryParse(raw);
      final qUrl = uri?.queryParameters['url']?.trim() ?? '';
      final qToken = uri?.queryParameters['token']?.trim() ?? '';
      if (qUrl.isNotEmpty && qToken.isNotEmpty) {
        _serverUrlCtrl.text = qUrl;
        _serverTokenCtrl.text = qToken;
      } else if (qUrl.isNotEmpty) {
        _serverUrlCtrl.text = qUrl;
      } else {
        _serverUrlCtrl.text = raw;
      }
    } else {
      _serverUrlCtrl.text = raw;
    }
    _persistConfig(_mergedTextConfig());
    _showToast(txt.pastedDone);
  }

  Future<void> _onPasteServerToken(UiText txt) async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    if (_confirmDeletePath != null) {
      setState(() => _confirmDeletePath = null);
    }
    ClipboardData? data;
    try {
      data = await Clipboard.getData(Clipboard.kTextPlain);
    } catch (_) {
      return;
    }
    final raw = data?.text?.trim() ?? '';
    if (!mounted || _isBusy || raw.isEmpty) return;
    _serverTokenCtrl.text = raw;
    _persistConfig(_mergedTextConfig());
    _showToast(txt.pastedDone);
  }

  Future<void> _onToggleCloudRevisions() async {
    HapticFeedback.selectionClick();
    FocusManager.instance.primaryFocus?.unfocus();
    if (!_isBusy) {
      _flushTextFields();
    }
    final nextExpanded = !_revisionsExpanded;
    setState(() {
      _confirmDeletePath = null;
      _revisionsExpanded = nextExpanded;
    });
    if (nextExpanded && !_revisionsFetchedOnce) {
      await _onRefreshCloudRevisions();
    }
  }

  Future<void> _onRefreshCloudRevisions() async {
    if (widget.syncService.loadingRevisions || _isBusy) return;
    _flushTextFields();
    final expectedUrl = _mergedTextConfig().normalizedServerUrl;
    try {
      await widget.syncService.listServerRevisions(widget.controller);
      if (!mounted) return;
      final cur = widget.syncService.loadConfig(widget.controller);
      if (cur.serverEnabled && cur.normalizedServerUrl == expectedUrl) {
        setState(() => _revisionsFetchedOnce = true);
      }
    } catch (e) {
      if (!mounted) return;
      final cur = widget.syncService.loadConfig(widget.controller);
      if (!cur.serverEnabled || cur.normalizedServerUrl != expectedUrl) return;
      _showToast(
        widget.syncService.formatError(e, widget.controller.prefs.lang),
        isError: true,
      );
    }
  }

  Future<void> _onInspectRemoteRevision(RemoteRevisionEntry entry) async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    final expectedUrl = _mergedTextConfig().normalizedServerUrl;
    final beforeCur = widget.syncService.loadConfig(widget.controller);
    if (!beforeCur.serverEnabled ||
        beforeCur.normalizedServerUrl != expectedUrl) {
      return;
    }
    setState(() {
      _confirmDeletePath = null;
      _localToast = null;
    });
    try {
      final fetched = await widget.syncService.fetchAndInspectServerRevision(
        widget.controller,
        entry.rev,
      );
      if (!mounted) return;
      final cur = widget.syncService.loadConfig(widget.controller);
      if (!cur.serverEnabled || cur.normalizedServerUrl != expectedUrl) {
        return;
      }
      setState(() {
        _pendingRestore = (
          name: fetched.name,
          raw: fetched.raw,
          info: fetched.info,
          rev: fetched.rev,
        );
        _localToast = null;
      });
      widget.onScrollToTop?.call();
    } catch (e) {
      _showToast(
        widget.syncService.formatError(e, widget.controller.prefs.lang),
        isError: true,
      );
    }
  }

  Future<void> _onTestServer() async {
    if (_isBusy) return;
    HapticFeedback.selectionClick();
    FocusManager.instance.primaryFocus?.unfocus();
    _flushTextFields();
    final cfg = _mergedTextConfig();
    setState(() {
      _testingServer = true;
      _confirmDeletePath = null;
      _localToast = null;
    });
    try {
      final res = await widget.syncService.testServerConnection(
        serverUrl: cfg.serverUrl,
        token: cfg.serverToken,
        lang: widget.controller.prefs.lang,
      );
      _showToast(res.message, isError: !res.ok);
    } catch (e) {
      _showToast(
        widget.syncService.formatError(e, widget.controller.prefs.lang),
        isError: true,
      );
    } finally {
      if (mounted) {
        setState(() => _testingServer = false);
      }
    }
  }

  Future<void> _onSyncServer() async {
    if (_isBusy) return;
    HapticFeedback.lightImpact();
    FocusManager.instance.primaryFocus?.unfocus();
    _confirmDeletePath = null;
    _persistConfig(_mergedTextConfig());
    final expectedUrl = _mergedTextConfig().normalizedServerUrl;
    try {
      final res = await widget.syncService.syncWithServer(widget.controller);
      if (!mounted) return;
      if (widget.controller.bridge != null) {
        _config = widget.syncService.loadConfig(widget.controller);
      }
      if (res.outcome == ServerSyncOutcome.pushed ||
          res.outcome == ServerSyncOutcome.pulled) {
        final cur = widget.syncService.loadConfig(widget.controller);
        if (_revisionsExpanded &&
            cur.serverEnabled &&
            cur.normalizedServerUrl == expectedUrl) {
          unawaited(_onRefreshCloudRevisions());
        } else {
          _revisionsFetchedOnce = false;
        }
      }
      if (res.message != null && res.message!.isNotEmpty) {
        _showToast(
          res.message!,
          isError: res.outcome == ServerSyncOutcome.error,
        );
      } else {
        setState(() {});
      }
    } catch (e) {
      _showToast(
        widget.syncService.formatError(e, widget.controller.prefs.lang),
        isError: true,
      );
    }
  }

  String _formatSnapshotTime(DateTime utc) {
    final local = utc.toLocal();
    final mm = local.month.toString().padLeft(2, '0');
    final dd = local.day.toString().padLeft(2, '0');
    final hh = local.hour.toString().padLeft(2, '0');
    final mi = local.minute.toString().padLeft(2, '0');
    return '$mm/$dd $hh:$mi';
  }

  String _formatRemoteTime(String iso) {
    final trimmed = iso.trim();
    if (trimmed.isEmpty) return '';
    final dt = DateTime.tryParse(trimmed);
    if (dt == null) return '';
    return _formatSnapshotTime(dt.toUtc());
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: Listenable.merge([widget.controller, widget.syncService]),
      builder: (context, _) {
        final prefs = widget.controller.prefs;
        final pal = Day0Palette.forTheme(prefs.darkMode, prefs.colorScheme);
        final txt = UiText(prefs.lang);
        final reduce = day0ReduceMotion(context);
        final ss = widget.syncService;
        final isBusy = _isBusy;
        final conflict = ss.pendingConflict;
        final allSnapshots = ss.localSnapshots;
        final visibleSnapshots = (_snapshotsExpanded
                ? allSnapshots.take(10)
                : allSnapshots.take(3))
            .toList(growable: false);
        final stMeta = widget.controller.stMeta();
        final displayCfg = widget.controller.bridge != null
            ? ss.loadConfig(widget.controller)
            : _config;
        final folderLabel = ss.backupFolderLabel(displayCfg);
        final effectiveServerCfg = _mergedTextConfig();

        final bannerText = _localToast ?? ss.errorMessage ?? ss.statusMessage;
        final bannerError = _localToast != null
            ? _localToastError
            : ss.errorMessage != null;

        return GestureDetector(
          behavior: HitTestBehavior.translucent,
          onTap: _confirmDeletePath != null
              ? () => setState(() => _confirmDeletePath = null)
              : null,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SettingsSubpageHeader(
                title: txt.backupTitle,
                pal: pal,
                onBack: () {
                  FocusManager.instance.primaryFocus?.unfocus();
                  _flushTextFields();
                  ss.clearMessages();
                  ss.clearRemoteRevisions();
                  widget.onBack();
                },
                trailing: isBusy
                    ? SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(
                          strokeWidth: 2,
                          color: pal.todayBadgeBg,
                        ),
                      )
                    : null,
              ),
              if (bannerText != null && bannerText.isNotEmpty) ...[
                _InlineStatusBanner(
                  text: bannerText,
                  isError: bannerError,
                  pal: pal,
                  onDismiss: () {
                    ss.clearMessages();
                    setState(() => _localToast = null);
                  },
                ),
                const SizedBox(height: 10),
              ],
              // 内联冲突解决卡片（零二级弹窗）
              if (conflict != null) ...[
                _buildConflictCard(conflict, isBusy, pal, txt),
                const SizedBox(height: 12),
              ],
              // 内联恢复预览卡片（零二级弹窗）
              if (_pendingRestore != null) ...[
                _buildPendingRestoreCard(_pendingRestore!, isBusy, pal, txt),
                const SizedBox(height: 12),
              ],
              // 本地数据概览 3 列状态条
              _buildLocalStatsStrip(pal, txt, stMeta),
              const SizedBox(height: 14),
              // 分组 1：本地备份
              _SectionLabel(
                txt.localBackup,
                pal: pal,
                trailingText: displayCfg.lastLocalBackupTs > 0
                    ? txt.relativeSyncTime(displayCfg.lastLocalBackupTs)
                    : null,
              ),
              _InsetCard(
                pal: pal,
                children: [
                  _SwitchCell(
                    label: txt.autoBackup,
                    value: displayCfg.autoEnabled,
                    pal: pal,
                    onChanged: (v) {
                      HapticFeedback.selectionClick();
                      _confirmDeletePath = null;
                      _persistConfig(
                        _mergedTextConfig().copyWith(autoEnabled: v),
                      );
                    },
                  ),
                  _hairline(pal),
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 14,
                      vertical: 9,
                    ),
                    child: Row(
                      children: [
                        SizedBox(
                          width: 80,
                          child: Text(
                            txt.backupInterval,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 13.5,
                              fontWeight: FontWeight.w500,
                              color: pal.textPrimary,
                            ),
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: SlidingSegmentedPill(
                            labels: [txt.intervalHourly, txt.intervalDaily],
                            selectedIndex:
                                displayCfg.interval == BackupInterval.daily
                                    ? 1
                                    : 0,
                            pal: pal,
                            height: 32,
                            fontSize: 12,
                            onSelected: (idx) {
                              _confirmDeletePath = null;
                              _persistConfig(
                                _mergedTextConfig().copyWith(
                                  interval: idx == 1
                                      ? BackupInterval.daily
                                      : BackupInterval.hourly,
                                ),
                              );
                            },
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (!Platform.isIOS) ...[
                    _hairline(pal),
                    // 同步目录行（Android SAF 外部备份目录）
                    GestureDetector(
                      key: const ValueKey('backup-pick-folder'),
                      behavior: HitTestBehavior.opaque,
                      onTap: isBusy ? null : _onPickBackupFolder,
                      child: Padding(
                        padding: const EdgeInsets.fromLTRB(14, 10, 10, 10),
                        child: Row(
                          children: [
                            Icon(
                              Icons.folder_outlined,
                              size: 18,
                              color: isBusy ? pal.textMuted : pal.todayBadgeBg,
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Row(
                                mainAxisAlignment:
                                    MainAxisAlignment.spaceBetween,
                                children: [
                                  Flexible(
                                    child: Text(
                                      txt.backupFolder,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: TextStyle(
                                        fontSize: 14,
                                        fontWeight: FontWeight.w500,
                                        color: isBusy
                                            ? pal.textMuted
                                            : pal.textPrimary,
                                      ),
                                    ),
                                  ),
                                  const SizedBox(width: 10),
                                  Flexible(
                                    child: Text(
                                      folderLabel.isNotEmpty
                                          ? folderLabel
                                          : txt.defaultFolder,
                                      textAlign: TextAlign.end,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: TextStyle(
                                        fontSize: 13,
                                        color: pal.textSecondary,
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            if (displayCfg.localDir.isNotEmpty) ...[
                              const SizedBox(width: 4),
                              GestureDetector(
                                key: const ValueKey('backup-reset-folder'),
                                behavior: HitTestBehavior.opaque,
                                onTap: isBusy ? null : _onResetBackupFolder,
                                child: Tooltip(
                                  message: txt.resetDefault,
                                  child: SizedBox(
                                    width: 28,
                                    height: 28,
                                    child: Icon(
                                      Icons.close_rounded,
                                      size: 16,
                                      color: pal.textMuted,
                                    ),
                                  ),
                                ),
                              ),
                            ] else ...[
                              const SizedBox(width: 4),
                              Icon(
                                Icons.chevron_right_rounded,
                                size: 18,
                                color: pal.textMuted,
                              ),
                            ],
                          ],
                        ),
                      ),
                    ),
                  ],
                  _hairline(pal),
                  // 2×2 高扫视动作网格
                  Padding(
                    padding: const EdgeInsets.all(12),
                    child: Column(
                      children: [
                        Row(
                          children: [
                            Expanded(
                              child: _ActionTile(
                                key: const ValueKey('backup-create-snapshot'),
                                icon: Icons.camera_outlined,
                                label: txt.createSnapshot,
                                pal: pal,
                                disabled: isBusy,
                                onTap: () => _onCreateSnapshot(txt),
                              ),
                            ),
                            const SizedBox(width: 8),
                            Expanded(
                              child: _ActionTile(
                                key: const ValueKey('backup-export-file'),
                                icon: Icons.save_alt_rounded,
                                label: txt.exportBackup,
                                pal: pal,
                                disabled: isBusy,
                                onTap: () => _onExportBackup(txt),
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: 8),
                        Row(
                          children: [
                            Expanded(
                              child: _ActionTile(
                                key: const ValueKey('backup-share-file'),
                                icon: Icons.ios_share_rounded,
                                label: txt.shareBackup,
                                pal: pal,
                                disabled: isBusy,
                                onTap: () => _onShareBackupFile(txt),
                              ),
                            ),
                            const SizedBox(width: 8),
                            Expanded(
                              child: _ActionTile(
                                key: const ValueKey('backup-import-file'),
                                icon: Icons.file_open_outlined,
                                label: txt.importBackup,
                                pal: pal,
                                disabled: isBusy,
                                onTap: _onPickBackup,
                              ),
                            ),
                          ],
                        ),
                      ],
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 14),
              // 分组 2：可折叠本地快照列表（默认 3 条，展开最多 10 条）
              _SectionLabel(
                txt.localSnapshots,
                pal: pal,
                trailing: allSnapshots.isNotEmpty
                    ? Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 7,
                          vertical: 1.5,
                        ),
                        decoration: BoxDecoration(
                          color: pal.bgPill,
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Text(
                          '${allSnapshots.length}',
                          style: TextStyle(
                            fontSize: 11,
                            fontWeight: FontWeight.w600,
                            color: pal.textSecondary,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      )
                    : null,
              ),
              _InsetCard(
                pal: pal,
                children: allSnapshots.isEmpty
                    ? [
                        Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 14,
                            vertical: 13,
                          ),
                          child: Text(
                            txt.noSnapshots,
                            style: TextStyle(
                              fontSize: 13,
                              color: pal.textMuted,
                            ),
                          ),
                        ),
                      ]
                    : [
                        AnimatedSize(
                          duration: reduce
                              ? Duration.zero
                              : kDay0DurationControl,
                          curve: kDay0CurveOut,
                          alignment: Alignment.topCenter,
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              for (
                                var i = 0;
                                i < visibleSnapshots.length;
                                i++
                              ) ...[
                                if (i > 0) _hairline(pal),
                                _buildSnapshotRow(
                                  visibleSnapshots[i],
                                  isBusy,
                                  pal,
                                  txt,
                                ),
                              ],
                            ],
                          ),
                        ),
                        if (allSnapshots.length > 3) ...[
                          _hairline(pal),
                          GestureDetector(
                            key: const ValueKey('backup-snapshots-toggle'),
                            behavior: HitTestBehavior.opaque,
                            onTap: () {
                              HapticFeedback.selectionClick();
                              setState(() {
                                _confirmDeletePath = null;
                                _snapshotsExpanded = !_snapshotsExpanded;
                              });
                            },
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 14,
                                vertical: 10,
                              ),
                              child: Row(
                                mainAxisAlignment: MainAxisAlignment.center,
                                children: [
                                  Flexible(
                                    child: Text(
                                      _snapshotsExpanded
                                          ? txt.collapseLabel
                                          : txt.expandAllCount(
                                              allSnapshots.length,
                                            ),
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: TextStyle(
                                        fontSize: 12.5,
                                        fontWeight: FontWeight.w600,
                                        color: pal.todayBadgeBg,
                                        fontFeatures: const [
                                          FontFeature.tabularFigures(),
                                        ],
                                      ),
                                    ),
                                  ),
                                  const SizedBox(width: 4),
                                  Icon(
                                    _snapshotsExpanded
                                        ? Icons.keyboard_arrow_up_rounded
                                        : Icons.keyboard_arrow_down_rounded,
                                    size: 16,
                                    color: pal.todayBadgeBg,
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ],
                      ],
              ),
              const SizedBox(height: 14),
              // 分组 3：自托管服务器（day0-server）可折叠卡片
              _InsetCard(
                pal: pal,
                children: [
                  _SwitchCell(
                    key: const ValueKey('server-enabled-switch'),
                    label: txt.syncServer,
                    value: displayCfg.serverEnabled,
                    enabled: !isBusy,
                    pal: pal,
                    onChanged: (v) {
                      HapticFeedback.selectionClick();
                      _confirmDeletePath = null;
                      if (!v) {
                        FocusManager.instance.primaryFocus?.unfocus();
                      }
                      _persistConfig(
                        _mergedTextConfig().copyWith(serverEnabled: v),
                      );
                    },
                  ),
                  AnimatedSize(
                    duration: reduce ? Duration.zero : kDay0DurationControl,
                    curve: kDay0CurveOut,
                    alignment: Alignment.topCenter,
                    child: displayCfg.serverEnabled
                        ? Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              _hairline(pal),
                              _LabeledInputCell(
                                label: txt.serverUrl,
                                controller: _serverUrlCtrl,
                                hint: txt.serverUrlPlaceholder,
                                keyboardType: TextInputType.url,
                                enabled: !isBusy,
                                pal: pal,
                                onChanged: _onServerFieldChanged,
                                onEditingComplete: _flushTextFields,
                                trailing: GestureDetector(
                                  key: const ValueKey('server-paste-url'),
                                  behavior: HitTestBehavior.opaque,
                                  onTap: isBusy
                                      ? null
                                      : () => _onPasteServerUrl(txt),
                                  child: Tooltip(
                                    message: txt.pasteLabel,
                                    child: SizedBox(
                                      width: 32,
                                      height: 32,
                                      child: Icon(
                                        Icons.content_paste_rounded,
                                        size: 17,
                                        color: isBusy
                                            ? pal.textMuted
                                            : pal.textSecondary,
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                              _hairline(pal),
                              _LabeledInputCell(
                                label: txt.accessToken,
                                controller: _serverTokenCtrl,
                                hint: txt.accessTokenPlaceholder,
                                obscureText: _obscureToken,
                                enabled: !isBusy,
                                pal: pal,
                                onChanged: _onServerFieldChanged,
                                onEditingComplete: _flushTextFields,
                                trailing: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    GestureDetector(
                                      key: const ValueKey('server-paste-token'),
                                      behavior: HitTestBehavior.opaque,
                                      onTap: isBusy
                                          ? null
                                          : () => _onPasteServerToken(txt),
                                      child: Tooltip(
                                        message: txt.pasteLabel,
                                        child: SizedBox(
                                          width: 32,
                                          height: 32,
                                          child: Icon(
                                            Icons.content_paste_rounded,
                                            size: 17,
                                            color: isBusy
                                                ? pal.textMuted
                                                : pal.textSecondary,
                                          ),
                                        ),
                                      ),
                                    ),
                                    GestureDetector(
                                      behavior: HitTestBehavior.opaque,
                                      onTap: () => setState(
                                        () => _obscureToken = !_obscureToken,
                                      ),
                                      child: SizedBox(
                                        width: 32,
                                        height: 32,
                                        child: Icon(
                                          _obscureToken
                                              ? Icons.visibility_outlined
                                              : Icons.visibility_off_outlined,
                                          size: 18,
                                          color: pal.textMuted,
                                        ),
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                              _hairline(pal),
                              _LabeledInputCell(
                                label: txt.deviceName,
                                controller: _deviceNameCtrl,
                                hint: 'Day0-Mobile',
                                enabled: !isBusy,
                                pal: pal,
                                onChanged: (_) => _configDirty = true,
                                onEditingComplete: _flushTextFields,
                              ),
                              if (displayCfg.lastRemoteRev > 0 ||
                                  displayCfg.lastRemoteBackupTs > 0) ...[
                                _hairline(pal),
                                Padding(
                                  padding: const EdgeInsets.symmetric(
                                    horizontal: 14,
                                    vertical: 9,
                                  ),
                                  child: Row(
                                    children: [
                                      if (displayCfg.lastRemoteRev > 0)
                                        Text(
                                          txt.revisionLabel(
                                            displayCfg.lastRemoteRev,
                                          ),
                                          style: TextStyle(
                                            fontSize: 12,
                                            fontWeight: FontWeight.w600,
                                            color: pal.textSecondary,
                                            fontFeatures: const [
                                              FontFeature.tabularFigures(),
                                            ],
                                          ),
                                        ),
                                      const Spacer(),
                                      if (displayCfg.lastRemoteBackupTs > 0)
                                        Text(
                                          txt.relativeSyncTime(
                                            displayCfg.lastRemoteBackupTs,
                                          ),
                                          style: TextStyle(
                                            fontSize: 12,
                                            color: pal.textMuted,
                                            fontFeatures: const [
                                              FontFeature.tabularFigures(),
                                            ],
                                          ),
                                        ),
                                    ],
                                  ),
                                ),
                              ],
                              _hairline(pal),
                              Padding(
                                padding: const EdgeInsets.all(12),
                                child: Row(
                                  children: [
                                    Expanded(
                                      child: _PillButton(
                                        key: const ValueKey(
                                          'server-test-connection',
                                        ),
                                        label: txt.testConnection,
                                        bg: pal.bgPill,
                                        fg: pal.textPrimary,
                                        disabled: isBusy,
                                        onTap: _onTestServer,
                                      ),
                                    ),
                                    const SizedBox(width: 8),
                                    Expanded(
                                      child: _PillButton(
                                        key: const ValueKey('server-sync-now'),
                                        label: txt.syncNow,
                                        bg: pal.todayBadgeBg,
                                        fg: pal.todayBadgeFg,
                                        disabled: isBusy,
                                        onTap: _onSyncServer,
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                              // 可折叠云端历史版本（配置有效后显示）
                              if (effectiveServerCfg.hasValidServer) ...[
                                _hairline(pal),
                                _buildCloudRevisionsHeader(ss, isBusy, pal, txt),
                                AnimatedSize(
                                  duration: reduce
                                      ? Duration.zero
                                      : kDay0DurationControl,
                                  curve: kDay0CurveOut,
                                  alignment: Alignment.topCenter,
                                  child: _revisionsExpanded
                                      ? _buildCloudRevisionsBody(
                                          ss,
                                          isBusy,
                                          pal,
                                          txt,
                                        )
                                      : const SizedBox.shrink(),
                                ),
                              ],
                            ],
                          )
                        : const SizedBox.shrink(),
                  ),
                ],
              ),
              if (stMeta != null && stMeta.hasData) ...[
                const SizedBox(height: 14),
                _SectionLabel(txt.screenTime, pal: pal),
                _InsetCard(
                  pal: pal,
                  children: [
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 14,
                        vertical: 11,
                      ),
                      child: Row(
                        children: [
                          Icon(
                            Icons.desktop_windows_rounded,
                            size: 17,
                            color: pal.textSecondary,
                          ),
                          const SizedBox(width: 10),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                if (stMeta.sourceDevice != null &&
                                    stMeta.sourceDevice!.trim().isNotEmpty)
                                  Text(
                                    txt.stSyncedFrom(
                                      stMeta.sourceDevice!.trim(),
                                    ),
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: TextStyle(
                                      fontSize: 13.5,
                                      fontWeight: FontWeight.w600,
                                      color: pal.textPrimary,
                                    ),
                                  ),
                                Text(
                                  txt.stSyncedDays(stMeta.totalDays),
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: 12,
                                    color: pal.textSecondary,
                                    fontFeatures: const [
                                      FontFeature.tabularFigures(),
                                    ],
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                    _hairline(pal),
                    Padding(
                      padding: const EdgeInsets.all(12),
                      child: _PillButton(
                        key: const ValueKey('settings-clear-screen-time'),
                        label: txt.stClearData,
                        bg: pal.nowRed.withValues(
                          alpha: pal.dark ? 0.22 : 0.12,
                        ),
                        fg: pal.nowRed,
                        disabled: isBusy,
                        onTap: () {
                          HapticFeedback.mediumImpact();
                          widget.controller.clearScreenTime();
                          _showToast(txt.stCleared);
                        },
                      ),
                    ),
                  ],
                ),
              ],
            ],
          ),
        );
      },
    );
  }

  Widget _buildLocalStatsStrip(
    Day0Palette pal,
    UiText txt,
    StMeta? stMeta,
  ) {
    final stDays = (stMeta != null && stMeta.hasData) ? stMeta.totalDays : 0;

    Widget buildCell(int value, String label) {
      return Expanded(
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 11),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              FittedBox(
                fit: BoxFit.scaleDown,
                child: Text(
                  '$value',
                  maxLines: 1,
                  style: TextStyle(
                    fontSize: 16,
                    fontWeight: FontWeight.w700,
                    color: pal.textPrimary,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
              const SizedBox(height: 2),
              FittedBox(
                fit: BoxFit.scaleDown,
                child: Text(
                  label,
                  maxLines: 1,
                  style: TextStyle(
                    fontSize: 11,
                    fontWeight: FontWeight.w500,
                    color: pal.textMuted,
                  ),
                ),
              ),
            ],
          ),
        ),
      );
    }

    return _InsetCard(
      key: const ValueKey('backup-local-stats-strip'),
      pal: pal,
      children: [
        IntrinsicHeight(
          child: Row(
            children: [
              buildCell(widget.controller.events.length, txt.eventsStatLabel),
              VerticalDivider(
                width: 0.6,
                thickness: 0.6,
                indent: 10,
                endIndent: 10,
                color: pal.gridLine,
              ),
              buildCell(widget.controller.todos.length, txt.todosStatLabel),
              VerticalDivider(
                width: 0.6,
                thickness: 0.6,
                indent: 10,
                endIndent: 10,
                color: pal.gridLine,
              ),
              buildCell(stDays, txt.screenTimeStatLabel),
            ],
          ),
        ),
      ],
    );
  }

  Widget _buildScreenTimePill(int days, Day0Palette pal, UiText txt) {
    final tint = pal.accent;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
      decoration: BoxDecoration(
        color: tint.withValues(alpha: pal.dark ? 0.20 : 0.11),
        borderRadius: BorderRadius.circular(999),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Icons.bar_chart_rounded, size: 12, color: tint),
          const SizedBox(width: 4),
          Text(
            txt.stSyncedDays(days),
            maxLines: 1,
            style: TextStyle(
              fontSize: 11,
              fontWeight: FontWeight.w600,
              color: tint,
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildCloudRevisionsHeader(
    Day0SyncService ss,
    bool busy,
    Day0Palette pal,
    UiText txt,
  ) {
    final count = ss.remoteRevisions.length;
    return GestureDetector(
      key: const ValueKey('server-revisions-toggle'),
      behavior: HitTestBehavior.opaque,
      onTap: _onToggleCloudRevisions,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 9, 10, 9),
        child: Row(
          children: [
            Icon(Icons.history_rounded, size: 18, color: pal.todayBadgeBg),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                txt.cloudRevisions,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 13.5,
                  fontWeight: FontWeight.w500,
                  color: pal.textPrimary,
                ),
              ),
            ),
            if (count > 0) ...[
              const SizedBox(width: 6),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 1.5),
                decoration: BoxDecoration(
                  color: pal.bgPill,
                  borderRadius: BorderRadius.circular(999),
                ),
                child: Text(
                  '$count',
                  style: TextStyle(
                    fontSize: 11,
                    fontWeight: FontWeight.w600,
                    color: pal.textSecondary,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ],
            if (_revisionsExpanded) ...[
              const SizedBox(width: 4),
              GestureDetector(
                key: const ValueKey('server-revisions-refresh'),
                behavior: HitTestBehavior.opaque,
                onTap: (busy || ss.loadingRevisions)
                    ? null
                    : () {
                        HapticFeedback.selectionClick();
                        unawaited(_onRefreshCloudRevisions());
                      },
                child: SizedBox(
                  width: 30,
                  height: 30,
                  child: Center(
                    child: ss.loadingRevisions
                        ? SizedBox(
                            width: 14,
                            height: 14,
                            child: CircularProgressIndicator(
                              strokeWidth: 2,
                              color: pal.todayBadgeBg,
                            ),
                          )
                        : Icon(
                            Icons.refresh_rounded,
                            size: 17,
                            color: busy ? pal.textMuted : pal.textSecondary,
                          ),
                  ),
                ),
              ),
            ],
            const SizedBox(width: 2),
            Icon(
              _revisionsExpanded
                  ? Icons.keyboard_arrow_up_rounded
                  : Icons.keyboard_arrow_down_rounded,
              size: 18,
              color: pal.textMuted,
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildCloudRevisionsBody(
    Day0SyncService ss,
    bool busy,
    Day0Palette pal,
    UiText txt,
  ) {
    final revs = ss.remoteRevisions.take(10).toList(growable: false);
    if (ss.loadingRevisions && revs.isEmpty) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          _hairline(pal),
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 16),
            child: Center(
              child: SizedBox(
                width: 16,
                height: 16,
                child: CircularProgressIndicator(
                  strokeWidth: 2,
                  color: pal.todayBadgeBg,
                ),
              ),
            ),
          ),
        ],
      );
    }
    if (revs.isEmpty) {
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _hairline(pal),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 13),
            child: Text(
              txt.noCloudRevisions,
              style: TextStyle(fontSize: 13, color: pal.textMuted),
            ),
          ),
        ],
      );
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final rev in revs) ...[
          _hairline(pal),
          _buildCloudRevisionRow(rev, ss.remoteHeadRev, busy, pal, txt),
        ],
      ],
    );
  }

  Widget _buildCloudRevisionRow(
    RemoteRevisionEntry rev,
    int headRev,
    bool busy,
    Day0Palette pal,
    UiText txt,
  ) {
    final isHead = rev.rev == headRev;
    final selected = _pendingRestore?.rev == rev.rev;
    final stamp = _formatRemoteTime(
      rev.receivedAt.trim().isNotEmpty ? rev.receivedAt : rev.exportedAt,
    );

    return GestureDetector(
      key: ValueKey('server-rev-${rev.rev}'),
      behavior: HitTestBehavior.opaque,
      onTap: busy ? null : () => _onInspectRemoteRevision(rev),
      child: Container(
        color: selected
            ? pal.accent.withValues(alpha: pal.dark ? 0.14 : 0.08)
            : Colors.transparent,
        padding: const EdgeInsets.fromLTRB(14, 9, 10, 9),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Row(
                          children: [
                            Flexible(
                              child: Text(
                                txt.revisionLabel(rev.rev),
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: TextStyle(
                                  fontSize: 13,
                                  fontWeight: FontWeight.w600,
                                  color: pal.textPrimary,
                                  fontFeatures: const [
                                    FontFeature.tabularFigures(),
                                  ],
                                ),
                              ),
                            ),
                            if (isHead) ...[
                              const SizedBox(width: 6),
                              Container(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 6,
                                  vertical: 1.5,
                                ),
                                decoration: BoxDecoration(
                                  color: pal.todayBadgeBg.withValues(
                                    alpha: pal.dark ? 0.22 : 0.12,
                                  ),
                                  borderRadius: BorderRadius.circular(6),
                                ),
                                child: Text(
                                  txt.currentHeadTag,
                                  style: TextStyle(
                                    fontSize: 10,
                                    fontWeight: FontWeight.w600,
                                    color: pal.todayBadgeBg,
                                  ),
                                ),
                              ),
                            ],
                            if (rev.hasScreenTime) ...[
                              const SizedBox(width: 6),
                              Icon(
                                Icons.bar_chart_rounded,
                                size: 13.5,
                                color: pal.accent,
                              ),
                            ],
                          ],
                        ),
                      ),
                      if (stamp.isNotEmpty) ...[
                        const SizedBox(width: 8),
                        Text(
                          stamp,
                          maxLines: 1,
                          style: TextStyle(
                            fontSize: 11,
                            color: pal.textMuted,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ],
                    ],
                  ),
                  const SizedBox(height: 3),
                  Wrap(
                    spacing: 8,
                    runSpacing: 2,
                    children: [
                      if (rev.deviceName.trim().isNotEmpty)
                        Text(
                          rev.deviceName.trim(),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 11.5,
                            fontWeight: FontWeight.w500,
                            color: pal.textSecondary,
                          ),
                        ),
                      Text(
                        txt.backupCounts(rev.eventsCount, rev.todosCount),
                        maxLines: 1,
                        style: TextStyle(
                          fontSize: 11.5,
                          color: pal.textSecondary,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                      if (rev.sizeBytes > 0)
                        Text(
                          txt.formatBytesCompact(rev.sizeBytes),
                          maxLines: 1,
                          style: TextStyle(
                            fontSize: 11.5,
                            color: pal.textMuted,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                    ],
                  ),
                ],
              ),
            ),
            const SizedBox(width: 4),
            Icon(
              Icons.chevron_right_rounded,
              size: 17,
              color: pal.textMuted,
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildSnapshotRow(
    LocalSnapshotEntry entry,
    bool busy,
    Day0Palette pal,
    UiText txt,
  ) {
    final confirmingDelete = _confirmDeletePath == entry.path;
    final countsText = txt.backupCounts(entry.eventsCount, entry.todosCount);
    final subtitle = entry.sizeBytes > 0
        ? '$countsText  ${txt.formatBytesCompact(entry.sizeBytes)}'
        : countsText;

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: busy ? null : () => _onInspectSnapshot(entry),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 9, 8, 9),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Flexible(
                        child: Text(
                          _formatSnapshotTime(entry.createdAtUtc),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 13.5,
                            fontWeight: FontWeight.w600,
                            color: pal.textPrimary,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                      if (entry.isSafety) ...[
                        const SizedBox(width: 6),
                        Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 6,
                            vertical: 1.5,
                          ),
                          decoration: BoxDecoration(
                            color: pal.todayBadgeBg.withValues(
                              alpha: pal.dark ? 0.22 : 0.12,
                            ),
                            borderRadius: BorderRadius.circular(6),
                          ),
                          child: Text(
                            txt.safetyTag,
                            style: TextStyle(
                              fontSize: 10,
                              fontWeight: FontWeight.w600,
                              color: pal.todayBadgeBg,
                            ),
                          ),
                        ),
                      ],
                    ],
                  ),
                  const SizedBox(height: 2),
                  Text(
                    subtitle,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      fontSize: 11.5,
                      color: pal.textSecondary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 4),
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: busy ? null : () => _onShareSnapshot(entry),
              child: SizedBox(
                width: 36,
                height: 36,
                child: Icon(
                  Icons.ios_share_rounded,
                  size: 17,
                  color: busy ? pal.textMuted : pal.textSecondary,
                ),
              ),
            ),
            if (confirmingDelete)
              GestureDetector(
                key: ValueKey('snapshot-confirm-delete-${entry.filename}'),
                behavior: HitTestBehavior.opaque,
                onTap: busy ? null : () => _onDeleteSnapshot(entry, txt),
                child: Padding(
                  padding: const EdgeInsets.symmetric(vertical: 2),
                  child: Container(
                    constraints: const BoxConstraints(minHeight: 32),
                    padding: const EdgeInsets.symmetric(
                      horizontal: 9,
                      vertical: 5,
                    ),
                    alignment: Alignment.center,
                    decoration: BoxDecoration(
                      color: pal.nowRed,
                      borderRadius: BorderRadius.circular(999),
                    ),
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(maxWidth: 80),
                      child: FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Text(
                          txt.confirmDelete,
                          maxLines: 1,
                          softWrap: false,
                          style: const TextStyle(
                            fontSize: 11.5,
                            fontWeight: FontWeight.w600,
                            color: Colors.white,
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              )
            else
              GestureDetector(
                key: ValueKey('snapshot-delete-${entry.filename}'),
                behavior: HitTestBehavior.opaque,
                onTap: busy
                    ? null
                    : () {
                        HapticFeedback.selectionClick();
                        setState(() => _confirmDeletePath = entry.path);
                      },
                child: SizedBox(
                  width: 36,
                  height: 36,
                  child: Icon(
                    Icons.delete_outline_rounded,
                    size: 18,
                    color: pal.textMuted,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _buildPendingRestoreCard(
    ({String name, String raw, BackupInspectInfo info, int? rev}) pending,
    bool busy,
    Day0Palette pal,
    UiText txt,
  ) {
    final canPromote =
        pending.rev != null && pending.rev != widget.syncService.remoteHeadRev;

    return Container(
      key: const ValueKey('backup-restore-preview-card'),
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: pal.accent.withValues(alpha: 0.55),
          width: 1.1,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Icon(Icons.restore_rounded, size: 17, color: pal.accent),
              const SizedBox(width: 6),
              Expanded(
                child: Text(
                  txt.restorePreview,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 14,
                    fontWeight: FontWeight.w700,
                    color: pal.textPrimary,
                  ),
                ),
              ),
              if (pending.rev != null) ...[
                Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 7,
                    vertical: 2,
                  ),
                  decoration: BoxDecoration(
                    color: pal.bgPill,
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Text(
                    txt.revisionLabel(pending.rev!),
                    style: TextStyle(
                      fontSize: 11,
                      fontWeight: FontWeight.w600,
                      color: pal.textSecondary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
                const SizedBox(width: 6),
              ],
              GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: busy
                    ? null
                    : () => setState(() => _pendingRestore = null),
                child: Icon(
                  Icons.close_rounded,
                  size: 17,
                  color: pal.textMuted,
                ),
              ),
            ],
          ),
          if (pending.rev == null ||
              pending.name != txt.revisionLabel(pending.rev!)) ...[
            const SizedBox(height: 8),
            Text(
              pending.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12.5,
                fontWeight: FontWeight.w600,
                color: pal.textPrimary,
              ),
            ),
            const SizedBox(height: 4),
          ] else
            const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 4,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Text(
                txt.backupCounts(
                  pending.info.eventsCount,
                  pending.info.todosCount,
                ),
                style: TextStyle(
                  fontSize: 12,
                  color: pal.textSecondary,
                  fontFeatures: const [FontFeature.tabularFigures()],
                ),
              ),
              if (pending.info.deviceName.trim().isNotEmpty)
                Text(
                  pending.info.deviceName.trim(),
                  style: TextStyle(fontSize: 12, color: pal.textMuted),
                ),
              if (pending.info.hasScreenTime)
                _buildScreenTimePill(pending.info.screenTimeDays, pal, txt),
            ],
          ),
          const SizedBox(height: 12),
          Row(
            children: [
              Expanded(
                child: _PillButton(
                  key: const ValueKey('restore-mode-merge'),
                  label: txt.mergeRestore,
                  bg: pal.todayBadgeBg,
                  fg: pal.todayBadgeFg,
                  disabled: busy,
                  onTap: () => _onConfirmRestore(RestoreMode.merge, txt),
                ),
              ),
              const SizedBox(width: 8),
              Expanded(
                child: _PillButton(
                  key: const ValueKey('restore-mode-replace'),
                  label: txt.replaceRestore,
                  bg: pal.nowRed.withValues(alpha: pal.dark ? 0.22 : 0.12),
                  fg: pal.nowRed,
                  disabled: busy,
                  onTap: () => _onConfirmRestore(RestoreMode.replace, txt),
                ),
              ),
            ],
          ),
          if (canPromote) ...[
            const SizedBox(height: 8),
            _PillButton(
              key: const ValueKey('restore-promote-rev'),
              label: txt.promoteRevision,
              bg: pal.bgPill,
              fg: pal.textPrimary,
              disabled: busy,
              onTap: () => _onPromoteRevision(pending.rev!, txt),
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildConflictCard(
    ServerSyncConflict conflict,
    bool busy,
    Day0Palette pal,
    UiText txt,
  ) {
    final amber = pal.card(CalendarColor.amber).bar;
    final mint = pal.card(CalendarColor.mint).bar;
    final remoteDevice = (conflict.diff?.remoteDevice.trim().isNotEmpty == true)
        ? conflict.diff!.remoteDevice.trim()
        : conflict.remoteInfo.deviceName.trim();
    final conflictCount = conflict.conflictCount;
    final totalAdded = conflict.diff?.summary.totalAdded ?? 0;
    final totalSafe = conflict.diff?.summary.totalSafeChanges ?? 0;

    return GestureDetector(
      key: const ValueKey('backup-open-conflict-resolver'),
      behavior: HitTestBehavior.opaque,
      onTap: busy
          ? null
          : () {
              HapticFeedback.selectionClick();
              widget.onOpenConflict?.call();
            },
      child: Container(
        padding: const EdgeInsets.fromLTRB(13, 12, 10, 12),
        decoration: BoxDecoration(
          color: pal.bgElevated,
          borderRadius: BorderRadius.circular(14),
          border: Border.all(
            color: amber.withValues(alpha: pal.dark ? 0.55 : 0.50),
            width: 1.0,
          ),
        ),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Container(
                        width: 8,
                        height: 8,
                        decoration: BoxDecoration(
                          color: amber,
                          shape: BoxShape.circle,
                        ),
                      ),
                      const SizedBox(width: 7),
                      Flexible(
                        child: Text(
                          txt.syncConflictTitle,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 14,
                            fontWeight: FontWeight.w700,
                            color: pal.textPrimary,
                          ),
                        ),
                      ),
                      if (remoteDevice.isNotEmpty) ...[
                        const SizedBox(width: 8),
                        Flexible(
                          child: Text(
                            remoteDevice,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 12,
                              fontWeight: FontWeight.w500,
                              color: pal.textSecondary,
                            ),
                          ),
                        ),
                      ],
                    ],
                  ),
                  const SizedBox(height: 7),
                  Wrap(
                    spacing: 6,
                    runSpacing: 4,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 7,
                          vertical: 2,
                        ),
                        decoration: BoxDecoration(
                          color: amber.withValues(
                            alpha: pal.dark ? 0.22 : 0.14,
                          ),
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Text(
                          conflict.isRollbackOnly
                              ? txt.rollbackTag
                              : txt.conflictCountShort(conflictCount),
                          style: TextStyle(
                            fontSize: 11,
                            fontWeight: FontWeight.w600,
                            color: amber,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                      if (totalAdded > 0)
                        Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 7,
                            vertical: 2,
                          ),
                          decoration: BoxDecoration(
                            color: mint.withValues(
                              alpha: pal.dark ? 0.20 : 0.12,
                            ),
                            borderRadius: BorderRadius.circular(999),
                          ),
                          child: Text(
                            txt.safeAddedShort(totalAdded),
                            style: TextStyle(
                              fontSize: 11,
                              fontWeight: FontWeight.w600,
                              color: mint,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        )
                      else if (totalSafe > 0)
                        Container(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 7,
                            vertical: 2,
                          ),
                          decoration: BoxDecoration(
                            color: pal.accent.withValues(
                              alpha: pal.dark ? 0.20 : 0.12,
                            ),
                            borderRadius: BorderRadius.circular(999),
                          ),
                          child: Text(
                            txt.safeChangesCountShort(totalSafe),
                            style: TextStyle(
                              fontSize: 11,
                              fontWeight: FontWeight.w600,
                              color: pal.accent,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ),
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 7,
                          vertical: 2,
                        ),
                        decoration: BoxDecoration(
                          color: pal.bgPill,
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Text(
                          txt.revisionLabel(conflict.remoteRev),
                          style: TextStyle(
                            fontSize: 11,
                            fontWeight: FontWeight.w600,
                            color: pal.textSecondary,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
            const SizedBox(width: 6),
            Icon(
              Icons.chevron_right_rounded,
              size: 19,
              color: pal.textMuted,
            ),
          ],
        ),
      ),
    );
  }
}

// ───────────────────────── 3. iCal (.ics) 订阅与导出子页 ─────────────────────────

class SettingsSyncSubpage extends StatefulWidget {
  final Day0Controller controller;
  final Day0SyncService syncService;
  final VoidCallback onBack;

  const SettingsSyncSubpage({
    super.key,
    required this.controller,
    required this.syncService,
    required this.onBack,
  });

  @override
  State<SettingsSyncSubpage> createState() => _SettingsSyncSubpageState();
}

class _SettingsSyncSubpageState extends State<SettingsSyncSubpage> {
  late GoogleCalendarConfig _gcal;
  bool _addingFeed = false;
  final TextEditingController _nameCtrl = TextEditingController();
  final TextEditingController _urlCtrl = TextEditingController();
  CalendarColor _newColor = CalendarColor.sky;
  String? _syncingFeedId;
  String? _localToast;
  bool _localToastError = false;

  @override
  void initState() {
    super.initState();
    _gcal = widget.syncService.loadGoogleConfig(widget.controller);
  }

  @override
  void dispose() {
    _nameCtrl.dispose();
    _urlCtrl.dispose();
    super.dispose();
  }

  void _saveGcal(GoogleCalendarConfig next) {
    _gcal = next;
    widget.syncService.saveGoogleConfig(widget.controller, next);
    if (mounted) setState(() {});
  }

  void _showToast(String msg, {bool isError = false}) {
    if (!mounted) return;
    setState(() {
      _localToast = msg;
      _localToastError = isError;
    });
  }

  static String _urlHost(String raw) {
    final trimmed = raw.trim();
    final uri = Uri.tryParse(trimmed);
    if (uri != null && uri.host.isNotEmpty) return uri.host;
    return trimmed;
  }

  void _addFeed(UiText txt) {
    var url = _urlCtrl.text.trim();
    final lower = url.toLowerCase();
    if (lower.startsWith('webcals://')) {
      url = 'https://${url.substring(10)}';
    } else if (lower.startsWith('webcal://')) {
      url = 'https://${url.substring(9)}';
    }
    final uri = Uri.tryParse(url);
    final scheme = uri?.scheme.toLowerCase();
    final valid =
        uri != null &&
        (scheme == 'https' || scheme == 'http') &&
        uri.host.isNotEmpty;
    if (!valid) {
      _showToast(txt.invalidUrl, isError: true);
      return;
    }
    final rawName = _nameCtrl.text.trim();
    final host = _urlHost(url);
    final existingIds = _gcal.icsFeeds.map((f) => f.id).toSet();
    final baseId = 'ics-${DateTime.now().millisecondsSinceEpoch}';
    var feedId = baseId;
    var seq = 2;
    while (existingIds.contains(feedId)) {
      feedId = '$baseId-$seq';
      seq += 1;
    }
    final feed = IcsFeedConfig(
      id: feedId,
      name: rawName.isEmpty ? host : rawName,
      url: url,
      color: _newColor,
      enabled: true,
    );
    HapticFeedback.lightImpact();
    FocusManager.instance.primaryFocus?.unfocus();
    _saveGcal(_gcal.copyWith(icsFeeds: [..._gcal.icsFeeds, feed]));
    _nameCtrl.clear();
    _urlCtrl.clear();
    setState(() {
      _addingFeed = false;
      _localToast = null;
    });
  }

  void _toggleFeed(IcsFeedConfig feed, bool enabled) {
    HapticFeedback.selectionClick();
    final next = [
      for (final f in _gcal.icsFeeds)
        f.id == feed.id ? f.copyWith(enabled: enabled) : f,
    ];
    _saveGcal(_gcal.copyWith(icsFeeds: next));
  }

  void _deleteFeed(IcsFeedConfig feed) {
    HapticFeedback.selectionClick();
    final next = _gcal.icsFeeds.where((f) => f.id != feed.id).toList();
    _saveGcal(_gcal.copyWith(icsFeeds: next));
    final source = 'ics:${feed.id}';
    final orphanIds = [
      for (final ev in widget.controller.events)
        if (ev.externalSource == source) ev.id,
    ];
    if (orphanIds.isNotEmpty) {
      widget.controller.applyEventBatch(deleteIds: orphanIds);
    }
  }

  Future<void> _syncSingleFeed(IcsFeedConfig feed, UiText txt) async {
    HapticFeedback.selectionClick();
    setState(() {
      _syncingFeedId = feed.id;
      _localToast = null;
    });
    try {
      final res = await widget.syncService.syncIcsFeed(widget.controller, feed);
      _showToast(txt.syncedFeedStats(res.upserted, res.deleted));
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    } finally {
      if (mounted) setState(() => _syncingFeedId = null);
    }
  }

  Future<void> _syncAllFeeds(UiText txt) async {
    HapticFeedback.lightImpact();
    if (_localToast != null) {
      setState(() => _localToast = null);
    }
    try {
      final res = await widget.syncService.syncAllIcsFeeds(widget.controller);
      if (res.error != null && res.error!.isNotEmpty) {
        _showToast(res.error!, isError: true);
      } else {
        _showToast(txt.syncedAllFeedsStats(res.feedsSynced, res.upserted));
      }
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    }
  }

  Future<void> _exportIcs(UiText txt) async {
    HapticFeedback.selectionClick();
    if (_localToast != null) {
      setState(() => _localToast = null);
    }
    try {
      final ok = await widget.syncService.exportIcsFile(widget.controller);
      if (ok) {
        _showToast(txt.exportedDone);
      }
    } catch (e) {
      _showToast(widget.syncService.formatError(e, txt.lang), isError: true);
    }
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: Listenable.merge([widget.controller, widget.syncService]),
      builder: (context, _) {
        final prefs = widget.controller.prefs;
        final pal = Day0Palette.forTheme(prefs.darkMode, prefs.colorScheme);
        final txt = UiText(prefs.lang);
        final ss = widget.syncService;
        final reduce = day0ReduceMotion(context);
        final feeds = _gcal.icsFeeds;
        final hasEnabledFeeds = feeds.any((f) => f.enabled);
        final bannerText = _localToast ?? ss.errorMessage;
        final bannerError = _localToast != null ? _localToastError : true;

        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SettingsSubpageHeader(
              title: txt.icsFeeds,
              pal: pal,
              onBack: () {
                FocusManager.instance.primaryFocus?.unfocus();
                ss.clearMessages();
                widget.onBack();
              },
              trailing: ss.busy
                  ? SizedBox(
                      width: 16,
                      height: 16,
                      child: CircularProgressIndicator(
                        strokeWidth: 2,
                        color: pal.todayBadgeBg,
                      ),
                    )
                  : null,
            ),
            if (bannerText != null && bannerText.isNotEmpty) ...[
              _InlineStatusBanner(
                text: bannerText,
                isError: bannerError,
                pal: pal,
                onDismiss: () {
                  ss.clearMessages();
                  setState(() => _localToast = null);
                },
              ),
              const SizedBox(height: 10),
            ],
            // 订阅列表分组卡
            _InsetCard(
              pal: pal,
              children: feeds.isEmpty
                  ? [
                      Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 14,
                          vertical: 14,
                        ),
                        child: Text(
                          txt.noIcsFeeds,
                          style: TextStyle(fontSize: 13, color: pal.textMuted),
                        ),
                      ),
                    ]
                  : [
                      for (var i = 0; i < feeds.length; i++) ...[
                        if (i > 0) _hairline(pal),
                        _buildFeedRow(feeds[i], ss.busy, pal, txt),
                      ],
                    ],
            ),
            const SizedBox(height: 12),
            // 内联「添加订阅」可展开卡片（零二级弹窗）
            _InsetCard(
              pal: pal,
              children: [
                GestureDetector(
                  key: const ValueKey('ics-toggle-add-card'),
                  behavior: HitTestBehavior.opaque,
                  onTap: () {
                    HapticFeedback.selectionClick();
                    final nextAdding = !_addingFeed;
                    if (!nextAdding) {
                      FocusManager.instance.primaryFocus?.unfocus();
                    }
                    setState(() => _addingFeed = nextAdding);
                  },
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 14,
                      vertical: 12,
                    ),
                    child: Row(
                      children: [
                        Icon(
                          Icons.add_circle_outline_rounded,
                          size: 18,
                          color: pal.todayBadgeBg,
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: Text(
                            txt.addFeed,
                            style: TextStyle(
                              fontSize: 14,
                              fontWeight: FontWeight.w600,
                              color: pal.textPrimary,
                            ),
                          ),
                        ),
                        Icon(
                          _addingFeed
                              ? Icons.keyboard_arrow_up_rounded
                              : Icons.keyboard_arrow_down_rounded,
                          size: 18,
                          color: pal.textMuted,
                        ),
                      ],
                    ),
                  ),
                ),
                AnimatedSize(
                  duration: reduce ? Duration.zero : kDay0DurationControl,
                  curve: kDay0CurveOut,
                  child: _addingFeed
                      ? Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            _hairline(pal),
                            _LabeledInputCell(
                              label: txt.feedName,
                              controller: _nameCtrl,
                              hint: txt.icsFeeds,
                              pal: pal,
                            ),
                            _hairline(pal),
                            _LabeledInputCell(
                              label: txt.feedUrl,
                              controller: _urlCtrl,
                              hint: txt.feedUrlPlaceholder,
                              keyboardType: TextInputType.url,
                              pal: pal,
                            ),
                            _hairline(pal),
                            // 10 色选色点阵（自动换行，360px 零溢出）
                            Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 14,
                                vertical: 10,
                              ),
                              child: Wrap(
                                spacing: 10,
                                runSpacing: 8,
                                children: [
                                  for (final col in CalendarColor.values)
                                    _buildColorDot(col, pal),
                                ],
                              ),
                            ),
                            _hairline(pal),
                            Padding(
                              padding: const EdgeInsets.all(12),
                              child: Row(
                                children: [
                                  Expanded(
                                    child: _PillButton(
                                      label: txt.cancel,
                                      bg: pal.bgPill,
                                      fg: pal.textSecondary,
                                      onTap: () {
                                        FocusManager.instance.primaryFocus
                                            ?.unfocus();
                                        _nameCtrl.clear();
                                        _urlCtrl.clear();
                                        setState(() => _addingFeed = false);
                                      },
                                    ),
                                  ),
                                  const SizedBox(width: 8),
                                  Expanded(
                                    child: _PillButton(
                                      key: const ValueKey('ics-save-feed'),
                                      label: txt.save,
                                      bg: pal.todayBadgeBg,
                                      fg: pal.todayBadgeFg,
                                      onTap: () => _addFeed(txt),
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ],
                        )
                      : const SizedBox.shrink(),
                ),
              ],
            ),
            const SizedBox(height: 12),
            // 底部动作：刷新全部订阅 + 导出 .ics
            _InsetCard(
              pal: pal,
              children: [
                _ActionCell(
                  key: const ValueKey('ics-refresh-all'),
                  icon: Icons.sync_rounded,
                  label: txt.refreshAllFeeds,
                  pal: pal,
                  disabled: ss.busy || !hasEnabledFeeds,
                  onTap: () => _syncAllFeeds(txt),
                ),
                _hairline(pal),
                _ActionCell(
                  key: const ValueKey('ics-export-file'),
                  icon: Icons.ios_share_rounded,
                  label: txt.exportIcs,
                  pal: pal,
                  disabled: ss.busy,
                  onTap: () => _exportIcs(txt),
                ),
              ],
            ),
          ],
        );
      },
    );
  }

  Widget _buildFeedRow(
    IcsFeedConfig feed,
    bool busy,
    Day0Palette pal,
    UiText txt,
  ) {
    final dotColor = pal.card(feed.color).bar;
    final syncingThis = _syncingFeedId == feed.id;

    return Padding(
      padding: const EdgeInsets.fromLTRB(14, 8, 8, 8),
      child: Row(
        children: [
          Container(
            width: 10,
            height: 10,
            decoration: BoxDecoration(
              color: feed.enabled ? dotColor : dotColor.withValues(alpha: 0.35),
              shape: BoxShape.circle,
            ),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  feed.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    fontSize: 13.5,
                    fontWeight: FontWeight.w600,
                    color: feed.enabled ? pal.textPrimary : pal.textMuted,
                  ),
                ),
                const SizedBox(height: 1.5),
                Text(
                  _urlHost(feed.url),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 11.5, color: pal.textMuted),
                ),
              ],
            ),
          ),
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: (busy || syncingThis)
                ? null
                : () => _syncSingleFeed(feed, txt),
            child: SizedBox(
              width: 30,
              height: 30,
              child: Center(
                child: syncingThis
                    ? SizedBox(
                        width: 14,
                        height: 14,
                        child: CircularProgressIndicator(
                          strokeWidth: 2,
                          color: pal.todayBadgeBg,
                        ),
                      )
                    : Icon(
                        Icons.sync_rounded,
                        size: 17,
                        color: pal.textSecondary,
                      ),
              ),
            ),
          ),
          Switch.adaptive(
            value: feed.enabled,
            activeTrackColor: pal.todayBadgeBg,
            onChanged: (v) => _toggleFeed(feed, v),
          ),
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: busy ? null : () => _deleteFeed(feed),
            child: SizedBox(
              width: 28,
              height: 30,
              child: Icon(
                Icons.delete_outline_rounded,
                size: 17,
                color: pal.textMuted,
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildColorDot(CalendarColor col, Day0Palette pal) {
    final fill = pal.card(col).bar;
    final selected = col == _newColor;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {
        HapticFeedback.selectionClick();
        setState(() => _newColor = col);
      },
      child: Container(
        width: 24,
        height: 24,
        alignment: Alignment.center,
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          border: selected
              ? Border.all(color: pal.textPrimary, width: 2.0)
              : null,
        ),
        child: Container(
          width: selected ? 16 : 20,
          height: selected ? 16 : 20,
          decoration: BoxDecoration(color: fill, shape: BoxShape.circle),
        ),
      ),
    );
  }
}

// ───────────────────────── 内部轻量 iOS Inset Grouped 组件 ─────────────────────────

Widget _hairline(Day0Palette pal) => Padding(
  padding: const EdgeInsets.only(left: 14),
  child: Divider(height: 0.6, thickness: 0.6, color: pal.gridLine),
);

class _SectionLabel extends StatelessWidget {
  final String text;
  final Day0Palette pal;
  final String? trailingText;
  final Widget? trailing;

  const _SectionLabel(
    this.text, {
    required this.pal,
    this.trailingText,
    this.trailing,
  });

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(6, 0, 6, 6),
      child: Row(
        children: [
          Expanded(
            child: Text(
              text,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12,
                fontWeight: FontWeight.w600,
                color: pal.textSecondary,
              ),
            ),
          ),
          if (trailingText != null && trailingText!.isNotEmpty) ...[
            const SizedBox(width: 8),
            Text(
              trailingText!,
              maxLines: 1,
              style: TextStyle(
                fontSize: 11.5,
                fontWeight: FontWeight.w500,
                color: pal.textMuted,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
          if (trailing != null) ...[
            const SizedBox(width: 6),
            trailing!,
          ],
        ],
      ),
    );
  }
}

class _InsetCard extends StatelessWidget {
  final Day0Palette pal;
  final List<Widget> children;

  const _InsetCard({super.key, required this.pal, required this.children});

  @override
  Widget build(BuildContext context) {
    return Container(
      decoration: BoxDecoration(
        color: pal.bgElevated,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(
          color: pal.border.withValues(alpha: pal.dark ? 0.65 : 0.85),
          width: 0.6,
        ),
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(14),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: children,
        ),
      ),
    );
  }
}

class _SwitchCell extends StatelessWidget {
  final String label;
  final bool value;
  final Day0Palette pal;
  final bool enabled;
  final ValueChanged<bool> onChanged;

  const _SwitchCell({
    super.key,
    required this.label,
    required this.value,
    required this.pal,
    this.enabled = true,
    required this.onChanged,
  });

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: enabled ? () => onChanged(!value) : null,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 5, 10, 5),
        child: Row(
          children: [
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 14,
                  fontWeight: FontWeight.w500,
                  color: enabled ? pal.textPrimary : pal.textMuted,
                ),
              ),
            ),
            Switch.adaptive(
              value: value,
              activeTrackColor: pal.todayBadgeBg,
              onChanged: enabled ? onChanged : null,
            ),
          ],
        ),
      ),
    );
  }
}

class _ActionTile extends StatelessWidget {
  final IconData icon;
  final String label;
  final Day0Palette pal;
  final bool disabled;
  final VoidCallback onTap;

  const _ActionTile({
    super.key,
    required this.icon,
    required this.label,
    required this.pal,
    this.disabled = false,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    return Opacity(
      opacity: disabled ? 0.5 : 1.0,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: disabled ? null : onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 11),
          decoration: BoxDecoration(
            color: pal.bgPill,
            borderRadius: BorderRadius.circular(11),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                icon,
                size: 19,
                color: disabled ? pal.textMuted : pal.todayBadgeBg,
              ),
              const SizedBox(height: 5),
              FittedBox(
                fit: BoxFit.scaleDown,
                child: Text(
                  label,
                  maxLines: 1,
                  softWrap: false,
                  style: TextStyle(
                    fontSize: 12.5,
                    fontWeight: FontWeight.w600,
                    color: disabled ? pal.textMuted : pal.textPrimary,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _ActionCell extends StatelessWidget {
  final IconData icon;
  final String label;
  final Day0Palette pal;
  final bool disabled;
  final VoidCallback onTap;

  const _ActionCell({
    super.key,
    required this.icon,
    required this.label,
    required this.pal,
    this.disabled = false,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    final fg = disabled ? pal.textMuted : pal.textPrimary;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: disabled ? null : onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
        child: Row(
          children: [
            Icon(
              icon,
              size: 18,
              color: disabled ? pal.textMuted : pal.todayBadgeBg,
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 14,
                  fontWeight: FontWeight.w500,
                  color: fg,
                ),
              ),
            ),
            Icon(Icons.chevron_right_rounded, size: 18, color: pal.textMuted),
          ],
        ),
      ),
    );
  }
}

class _LabeledInputCell extends StatelessWidget {
  final String label;
  final TextEditingController controller;
  final String hint;
  final TextInputType? keyboardType;
  final bool obscureText;
  final bool enabled;
  final Day0Palette pal;
  final ValueChanged<String>? onChanged;
  final VoidCallback? onEditingComplete;
  final Widget? trailing;

  const _LabeledInputCell({
    required this.label,
    required this.controller,
    required this.hint,
    this.keyboardType,
    this.obscureText = false,
    this.enabled = true,
    required this.pal,
    this.onChanged,
    this.onEditingComplete,
    this.trailing,
  });

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: EdgeInsets.fromLTRB(
        14,
        trailing != null ? 6 : 10,
        trailing != null ? 8 : 14,
        trailing != null ? 6 : 10,
      ),
      child: Row(
        children: [
          SizedBox(
            width: 84,
            child: Align(
              alignment: Alignment.centerLeft,
              child: FittedBox(
                fit: BoxFit.scaleDown,
                alignment: Alignment.centerLeft,
                child: Text(
                  label,
                  maxLines: 1,
                  softWrap: false,
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w500,
                    color: enabled ? pal.textSecondary : pal.textMuted,
                  ),
                ),
              ),
            ),
          ),
          const SizedBox(width: 8),
          Expanded(
            child: TextField(
              controller: controller,
              enabled: enabled,
              keyboardType: keyboardType,
              obscureText: obscureText,
              autocorrect: false,
              enableSuggestions: false,
              style: TextStyle(
                fontSize: 13.5,
                color: enabled ? pal.textPrimary : pal.textMuted,
              ),
              decoration: InputDecoration(
                hintText: hint,
                hintStyle: TextStyle(fontSize: 13, color: pal.textMuted),
                border: InputBorder.none,
                isDense: true,
                contentPadding: EdgeInsets.zero,
              ),
              onChanged: onChanged,
              onEditingComplete: onEditingComplete,
              onTapOutside: (enabled && onEditingComplete != null)
                  ? (_) => onEditingComplete!()
                  : null,
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}

class _PillButton extends StatelessWidget {
  final String label;
  final Color bg;
  final Color fg;
  final bool disabled;
  final VoidCallback onTap;

  const _PillButton({
    super.key,
    required this.label,
    required this.bg,
    required this.fg,
    this.disabled = false,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    return Opacity(
      opacity: disabled ? 0.5 : 1.0,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: disabled ? null : onTap,
        child: Container(
          height: 38,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: bg,
            borderRadius: BorderRadius.circular(11),
          ),
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Text(
              label,
              maxLines: 1,
              softWrap: false,
              style: TextStyle(
                fontSize: 13,
                fontWeight: FontWeight.w600,
                color: fg,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _InlineStatusBanner extends StatelessWidget {
  final String text;
  final bool isError;
  final Day0Palette pal;
  final VoidCallback? onDismiss;

  const _InlineStatusBanner({
    required this.text,
    required this.isError,
    required this.pal,
    this.onDismiss,
  });

  @override
  Widget build(BuildContext context) {
    final accent = isError ? pal.nowRed : pal.card(CalendarColor.mint).bar;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: accent.withValues(alpha: pal.dark ? 0.18 : 0.11),
        borderRadius: BorderRadius.circular(11),
      ),
      child: Row(
        children: [
          Icon(
            isError
                ? Icons.error_outline_rounded
                : Icons.check_circle_outline_rounded,
            size: 15,
            color: accent,
          ),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              text,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12.5,
                fontWeight: FontWeight.w500,
                color: isError ? pal.nowRed : pal.textPrimary,
              ),
            ),
          ),
          if (onDismiss != null) ...[
            const SizedBox(width: 6),
            GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: onDismiss,
              child: Icon(Icons.close_rounded, size: 15, color: pal.textMuted),
            ),
          ],
        ],
      ),
    );
  }
}
