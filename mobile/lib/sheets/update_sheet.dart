import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../services/updater_service.dart';
import '../state/day0_controller.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';

/// 更新公告与版本检查核心主体：
/// 同时复用于 `Day0SettingsSheet` 内部滑入子页与独立启动公告底卡 `showWhatsNewSheet`。
class Day0WhatsNewBody extends StatefulWidget {
  final Day0Controller controller;
  final Day0UpdaterService updater;
  final bool standalone;
  final VoidCallback? onClose;

  const Day0WhatsNewBody({
    super.key,
    required this.controller,
    required this.updater,
    this.standalone = false,
    this.onClose,
  });

  @override
  State<Day0WhatsNewBody> createState() => _Day0WhatsNewBodyState();
}

class _Day0WhatsNewBodyState extends State<Day0WhatsNewBody> {
  bool _openingDownload = false;
  bool _openDownloadFailed = false;

  Future<void> _onOpenDownload(ReleaseInfo release) async {
    if (_openingDownload) return;
    HapticFeedback.lightImpact();
    setState(() {
      _openingDownload = true;
      _openDownloadFailed = false;
    });
    var ok = false;
    try {
      ok = await widget.updater.openTrustedDownload(release);
    } catch (_) {
      ok = false;
    }
    if (!mounted) return;
    setState(() {
      _openingDownload = false;
      _openDownloadFailed = !ok;
    });
  }

  @override
  Widget build(BuildContext context) {
    final controller = widget.controller;
    final updater = widget.updater;
    final standalone = widget.standalone;
    final onClose = widget.onClose;

    return AnimatedBuilder(
      animation: Listenable.merge([controller, updater]),
      builder: (context, _) {
        final prefs = controller.prefs;
        final pal = Day0Palette.forTheme(prefs.darkMode, prefs.colorScheme);
        final txt = UiText(prefs.lang);
        final release = updater.latestRelease;
        final hasUpdate = updater.hasUpdate && release != null;
        final bundled = updater.bundledNotes(controller);
        final blocks = hasUpdate ? updater.latestNoteBlocks : bundled.blocks;
        final isChecking = updater.status == UpdateCheckStatus.checking;

        final headerTitle = hasUpdate
            ? (release.title.trim().isNotEmpty
                  ? release.title.trim()
                  : txt.updateAvailable)
            : (bundled.title.trim().isNotEmpty
                  ? bundled.title.trim()
                  : txt.whatsNew);

        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // 版本号胶囊 + 发布日期（如有）
            Wrap(
              spacing: 8,
              runSpacing: 6,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 10,
                    vertical: 4,
                  ),
                  decoration: BoxDecoration(
                    color: hasUpdate
                        ? pal.todayBadgeBg.withValues(
                            alpha: pal.dark ? 0.22 : 0.13,
                          )
                        : pal.bgPill,
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Text(
                    hasUpdate
                        ? 'v${release.version}'
                        : 'v${updater.currentVersion}',
                    style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w700,
                      color: hasUpdate ? pal.todayBadgeBg : pal.textPrimary,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
                if (hasUpdate && release.publishedDate.trim().isNotEmpty)
                  Text(
                    release.publishedDate.trim(),
                    style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w500,
                      color: pal.textMuted,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
              ],
            ),
            const SizedBox(height: 10),
            Text(
              headerTitle,
              style: TextStyle(
                fontSize: 16,
                fontWeight: FontWeight.w700,
                color: pal.textPrimary,
              ),
            ),
            const SizedBox(height: 12),
            // 结构化更新说明列表
            if (blocks.isNotEmpty)
              Container(
                padding: const EdgeInsets.fromLTRB(14, 10, 14, 12),
                decoration: BoxDecoration(
                  color: pal.bgElevated,
                  borderRadius: BorderRadius.circular(14),
                  border: Border.all(
                    color: pal.border.withValues(alpha: pal.dark ? 0.7 : 0.85),
                    width: 0.6,
                  ),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (var i = 0; i < blocks.length; i++)
                      _buildNoteBlock(blocks[i], pal, isFirst: i == 0),
                  ],
                ),
              ),
            // 状态反馈条（检查中 / 已是最新 / 错误）
            if (!hasUpdate &&
                (isChecking ||
                    updater.status == UpdateCheckStatus.upToDate ||
                    updater.status == UpdateCheckStatus.error)) ...[
              const SizedBox(height: 12),
              _buildStatusPill(
                pal: pal,
                txt: txt,
                isChecking: isChecking,
                isError: updater.status == UpdateCheckStatus.error,
                errorText: updater.error,
              ),
            ],
            if (hasUpdate && _openDownloadFailed) ...[
              const SizedBox(height: 12),
              _buildStatusPill(
                key: const ValueKey('update-open-download-error'),
                pal: pal,
                txt: txt,
                isChecking: false,
                isError: true,
                errorText: txt.openDownloadFailed,
              ),
            ],
            const SizedBox(height: 14),
            // 底部动作区
            if (hasUpdate) ...[
              _actionButton(
                key: const ValueKey('update-open-download'),
                label: txt.openDownload,
                bg: pal.todayBadgeBg,
                fg: pal.todayBadgeFg,
                loading: _openingDownload,
                onTap: _openingDownload ? null : () => _onOpenDownload(release),
              ),
              const SizedBox(height: 8),
              Row(
                children: [
                  Expanded(
                    child: _actionButton(
                      key: const ValueKey('update-skip-version'),
                      label: txt.skipVersion,
                      bg: pal.bgPill,
                      fg: pal.textSecondary,
                      onTap: () {
                        HapticFeedback.selectionClick();
                        controller.updatePrefs(
                          prefs.copyWith(skippedUpdateVersion: release.version),
                        );
                        onClose?.call();
                      },
                    ),
                  ),
                  if (onClose != null) ...[
                    const SizedBox(width: 8),
                    Expanded(
                      child: _actionButton(
                        key: const ValueKey('update-later'),
                        label: txt.later,
                        bg: pal.bgPill,
                        fg: pal.textPrimary,
                        onTap: () {
                          HapticFeedback.selectionClick();
                          onClose();
                        },
                      ),
                    ),
                  ],
                ],
              ),
            ] else
              Row(
                children: [
                  Expanded(
                    child: _actionButton(
                      key: const ValueKey('update-check-now'),
                      label: isChecking ? txt.checkingUpdates : txt.checkUpdates,
                      bg: standalone ? pal.bgPill : pal.todayBadgeBg,
                      fg: standalone ? pal.textPrimary : pal.todayBadgeFg,
                      loading: isChecking,
                      onTap: isChecking
                          ? null
                          : () {
                              HapticFeedback.selectionClick();
                              updater.checkForUpdates(controller, silent: false);
                            },
                    ),
                  ),
                  if (standalone && onClose != null) ...[
                    const SizedBox(width: 10),
                    Expanded(
                      child: _actionButton(
                        key: const ValueKey('update-got-it'),
                        label: txt.gotIt,
                        bg: pal.todayBadgeBg,
                        fg: pal.todayBadgeFg,
                        onTap: () {
                          HapticFeedback.selectionClick();
                          onClose();
                        },
                      ),
                    ),
                  ],
                ],
              ),
          ],
        );
      },
    );
  }

  Widget _buildNoteBlock(
    ReleaseNoteBlock block,
    Day0Palette pal, {
    required bool isFirst,
  }) {
    switch (block.kind) {
      case ReleaseNoteBlockKind.heading:
        return Padding(
          padding: EdgeInsets.only(top: isFirst ? 2 : 10, bottom: 4),
          child: Text(
            block.text,
            style: TextStyle(
              fontSize: 14,
              fontWeight: FontWeight.w700,
              color: pal.textPrimary,
              height: 1.35,
            ),
          ),
        );
      case ReleaseNoteBlockKind.bullet:
        return Padding(
          padding: const EdgeInsets.symmetric(vertical: 3),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Container(
                width: 5,
                height: 5,
                margin: const EdgeInsets.only(top: 6.5, right: 8),
                decoration: BoxDecoration(
                  color: pal.todayBadgeBg,
                  shape: BoxShape.circle,
                ),
              ),
              Expanded(
                child: Text(
                  block.text,
                  style: TextStyle(
                    fontSize: 13,
                    fontWeight: FontWeight.w400,
                    color: pal.textPrimary,
                    height: 1.45,
                  ),
                ),
              ),
            ],
          ),
        );
      case ReleaseNoteBlockKind.paragraph:
        return Padding(
          padding: const EdgeInsets.symmetric(vertical: 3),
          child: Text(
            block.text,
            style: TextStyle(
              fontSize: 13,
              fontWeight: FontWeight.w400,
              color: pal.textSecondary,
              height: 1.45,
            ),
          ),
        );
    }
  }

  Widget _buildStatusPill({
    Key? key,
    required Day0Palette pal,
    required UiText txt,
    required bool isChecking,
    required bool isError,
    required String? errorText,
  }) {
    final bg = isError
        ? pal.nowRed.withValues(alpha: pal.dark ? 0.18 : 0.10)
        : pal.bgPill;
    final fg = isError ? pal.nowRed : pal.textSecondary;

    return Container(
      key: key,
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(11),
      ),
      child: Row(
        children: [
          if (isChecking)
            SizedBox(
              width: 14,
              height: 14,
              child: CircularProgressIndicator(
                strokeWidth: 2,
                color: pal.todayBadgeBg,
              ),
            )
          else
            Icon(
              isError ? Icons.error_outline_rounded : Icons.check_circle_outline_rounded,
              size: 16,
              color: isError ? pal.nowRed : pal.card(CalendarColor.mint).bar,
            ),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              isChecking
                  ? txt.checkingUpdates
                  : (isError
                        ? ((errorText != null && errorText.trim().isNotEmpty)
                              ? errorText.trim()
                              : txt.checkUpdateFailed)
                        : txt.upToDate),
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(
                fontSize: 12.5,
                fontWeight: FontWeight.w500,
                color: fg,
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _actionButton({
    Key? key,
    required String label,
    required Color bg,
    required Color fg,
    bool loading = false,
    VoidCallback? onTap,
  }) {
    return GestureDetector(
      key: key,
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      child: Container(
        height: 42,
        padding: const EdgeInsets.symmetric(horizontal: 12),
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: bg,
          borderRadius: BorderRadius.circular(12),
        ),
        child: Row(
          mainAxisAlignment: MainAxisAlignment.center,
          mainAxisSize: MainAxisSize.min,
          children: [
            if (loading) ...[
              SizedBox(
                width: 14,
                height: 14,
                child: CircularProgressIndicator(strokeWidth: 2, color: fg),
              ),
              const SizedBox(width: 7),
            ],
            Flexible(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: TextStyle(
                  fontSize: 13.5,
                  fontWeight: FontWeight.w600,
                  color: fg,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// 独立单层「更新公告 / 新版本」底卡（关闭时自动记录 `lastSeenAnnouncementVersion`）。
Future<void> showWhatsNewSheet(
  BuildContext context, {
  required Day0Controller controller,
  required Day0UpdaterService updater,
  required Day0Palette pal,
  required UiText txt,
}) {
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    backgroundColor: Colors.transparent,
    barrierColor: Colors.black.withValues(
      alpha: controller.prefs.darkMode ? 0.44 : 0.22,
    ),
    builder: (sheetCtx) {
      return AnimatedBuilder(
        animation: controller,
        builder: (ctx, _) {
          final prefs = controller.prefs;
          final activePal = Day0Palette.forTheme(
            prefs.darkMode,
            prefs.colorScheme,
          );
          final bottomSafe = MediaQuery.paddingOf(ctx).bottom;
          final maxH = MediaQuery.sizeOf(ctx).height * 0.80;

          return ConstrainedBox(
            constraints: BoxConstraints(maxHeight: maxH),
            child: Container(
              padding: EdgeInsets.fromLTRB(18, 10, 18, bottomSafe + 18),
              decoration: BoxDecoration(
                color: activePal.dark ? activePal.bgWindow : activePal.bgSidebar,
                borderRadius: const BorderRadius.vertical(
                  top: Radius.circular(24),
                ),
                border: Border(
                  top: BorderSide(color: activePal.border, width: 0.8),
                ),
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Container(
                    width: 36,
                    height: 4,
                    margin: const EdgeInsets.only(bottom: 14),
                    decoration: BoxDecoration(
                      color: activePal.border,
                      borderRadius: BorderRadius.circular(999),
                    ),
                  ),
                  Flexible(
                    child: SingleChildScrollView(
                      physics: const BouncingScrollPhysics(),
                      child: Day0WhatsNewBody(
                        controller: controller,
                        updater: updater,
                        standalone: true,
                        onClose: () => Navigator.of(sheetCtx).pop(),
                      ),
                    ),
                  ),
                ],
              ),
            ),
          );
        },
      );
    },
  ).whenComplete(() {
    if (!context.mounted) return;
    try {
      final ver = updater.currentVersion.trim();
      if (ver.isNotEmpty &&
          controller.prefs.lastSeenAnnouncementVersion != ver) {
        controller.updatePrefs(
          controller.prefs.copyWith(lastSeenAnnouncementVersion: ver),
        );
      }
    } catch (_) {}
  });
}
