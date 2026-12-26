import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../models/day0_models.dart';
import '../theme/day0_i18n.dart';
import '../theme/day0_palette.dart';

/// iOS HIG 风格悬浮重复日程作用域操作表：
/// - 单行标题 + 细分隔线分组卡片（16px 圆角、行高 >= 48pt）+ 底部独立 8px 间距取消胶囊；
/// - 智能省略：首个实例仅展示 2 项（仅此日程 / 所有日程），后续实例展示 3 项（含此日程及之后）。
Future<RecurringScope?> showRecurringScopeSheet(
  BuildContext context, {
  required Day0Palette pal,
  required UiText txt,
  required bool isDelete,
  required bool isFirstOccurrence,
}) {
  HapticFeedback.mediumImpact();
  return showModalBottomSheet<RecurringScope>(
    context: context,
    isScrollControlled: true,
    backgroundColor: Colors.transparent,
    barrierColor: Colors.black.withValues(alpha: pal.dark ? 0.48 : 0.24),
    builder: (sheetCtx) {
      final bottomSafe = MediaQuery.paddingOf(sheetCtx).bottom;
      final maxH = MediaQuery.sizeOf(sheetCtx).height * 0.85;
      final actionColor = isDelete ? pal.nowRed : pal.accent;
      final borderColor = pal.border.withValues(alpha: pal.dark ? 0.72 : 0.65);
      final dividerColor = pal.border.withValues(alpha: pal.dark ? 0.80 : 0.75);

      Widget actionRow({
        required Key key,
        required String label,
        required RecurringScope scope,
      }) {
        return GestureDetector(
          key: key,
          behavior: HitTestBehavior.opaque,
          onTap: () {
            HapticFeedback.selectionClick();
            Navigator.of(sheetCtx).pop(scope);
          },
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 50),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
              child: Center(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  textAlign: TextAlign.center,
                  style: TextStyle(
                    fontSize: 16,
                    fontWeight: FontWeight.w500,
                    color: actionColor,
                  ),
                ),
              ),
            ),
          ),
        );
      }

      return SafeArea(
        top: false,
        bottom: false,
        child: Padding(
          padding: EdgeInsets.fromLTRB(12, 0, 12, bottomSafe + 10),
          child: Center(
            heightFactor: 1.0,
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: 420, maxHeight: maxH),
              child: SingleChildScrollView(
                physics: const BouncingScrollPhysics(),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Container(
                      decoration: BoxDecoration(
                        color: pal.bgElevated,
                        borderRadius: BorderRadius.circular(16),
                        border: Border.all(color: borderColor, width: 0.7),
                      ),
                      child: ClipRRect(
                        borderRadius: BorderRadius.circular(16),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            ConstrainedBox(
                              constraints: const BoxConstraints(minHeight: 42),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 16,
                                  vertical: 11,
                                ),
                                child: Center(
                                  child: Text(
                                    isDelete
                                        ? txt.recurringDeleteTitle
                                        : txt.recurringChangeTitle,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    textAlign: TextAlign.center,
                                    style: TextStyle(
                                      fontSize: 13,
                                      fontWeight: FontWeight.w600,
                                      color: pal.textMuted,
                                    ),
                                  ),
                                ),
                              ),
                            ),
                            Divider(
                              height: 0.6,
                              thickness: 0.6,
                              color: dividerColor,
                            ),
                            actionRow(
                              key: const ValueKey('recurring-scope-this'),
                              label: txt.recurringScopeThis,
                              scope: RecurringScope.thisOnly,
                            ),
                            if (!isFirstOccurrence) ...[
                              Divider(
                                height: 0.6,
                                thickness: 0.6,
                                color: dividerColor,
                              ),
                              actionRow(
                                key: const ValueKey(
                                  'recurring-scope-following',
                                ),
                                label: txt.recurringScopeFollowing,
                                scope: RecurringScope.following,
                              ),
                            ],
                            Divider(
                              height: 0.6,
                              thickness: 0.6,
                              color: dividerColor,
                            ),
                            actionRow(
                              key: const ValueKey('recurring-scope-all'),
                              label: txt.recurringScopeAll,
                              scope: RecurringScope.all,
                            ),
                          ],
                        ),
                      ),
                    ),
                    const SizedBox(height: 8),
                    GestureDetector(
                      key: const ValueKey('recurring-scope-cancel'),
                      behavior: HitTestBehavior.opaque,
                      onTap: () {
                        HapticFeedback.selectionClick();
                        Navigator.of(sheetCtx).pop(null);
                      },
                      child: Container(
                        constraints: const BoxConstraints(minHeight: 50),
                        padding: const EdgeInsets.symmetric(
                          horizontal: 16,
                          vertical: 12,
                        ),
                        decoration: BoxDecoration(
                          color: pal.bgElevated,
                          borderRadius: BorderRadius.circular(16),
                          border: Border.all(color: borderColor, width: 0.7),
                        ),
                        alignment: Alignment.center,
                        child: Text(
                          txt.cancel,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          textAlign: TextAlign.center,
                          style: TextStyle(
                            fontSize: 16,
                            fontWeight: FontWeight.w700,
                            color: pal.textPrimary,
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    },
  );
}
