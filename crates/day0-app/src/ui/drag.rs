use std::cell::Cell;
use std::rc::Rc;

use chrono::NaiveDate;
use gpui::{AnyElement, Bounds, CursorStyle, IntoElement, Pixels, Point, Styled, canvas};

use day0_core::layout::{SNAP_DEFAULT_MINS, SNAP_FINE_MINS};
use day0_core::model::{CalendarEvent, TodoItem};

/// 拖拽防误触死区（像素）：小于该位移松手视为正常单击，不触发拖拽。
pub const DRAG_THRESHOLD_PX: f32 = 4.0;
/// 边缘自动滚动触发热区（像素）。
pub const AUTO_SCROLL_EDGE_PX: f32 = 48.0;

/// 零成本坐标收集器：通过 `gpui::canvas` 在每帧 `prepaint` 写入真实屏幕矩形。
#[derive(Clone, Default)]
pub struct BoundsTracker(pub Rc<Cell<Bounds<Pixels>>>);

impl BoundsTracker {
    pub fn get(&self) -> Bounds<Pixels> {
        self.0.get()
    }

    /// 放进父容器内的绝对定位透明层，自动记录父容器的窗口绝对坐标边界。
    pub fn overlay(&self) -> AnyElement {
        let cell = self.0.clone();
        canvas(
            move |bounds, _, _| {
                cell.set(bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}

/// 所有支持的直接操纵（Direct Manipulation）拖拽手势类型。
#[derive(Clone, Debug)]
pub enum DragKind {
    /// 拖拽移动定时日程卡（同日上下改时间 / 跨列换日期 / 拖入右侧已打开待办抽屉退回或转为待办）
    MoveEvent {
        event: CalendarEvent,
        /// 当前被抓取卡片所在的渲染列日期（兼容重复日程的各天实例）
        display_date: NaiveDate,
        /// 鼠标按下点相对于卡片起始时间的分钟偏移（保持抓哪跟哪）
        grab_offset_mins: f32,
        target_date: NaiveDate,
        target_start_min: u16,
        target_end_min: u16,
        hover_todo_drawer: bool,
    },
    /// 拖拽卡片顶边调整开始时间
    ResizeTop {
        event: CalendarEvent,
        display_date: NaiveDate,
        target_start_min: u16,
    },
    /// 拖拽卡片上方附着的「提前准备/行程时间」顶边调整准备时长（拖至 0m 可清除）
    ResizePrep {
        event: CalendarEvent,
        display_date: NaiveDate,
        target_prep_mins: u16,
    },
    /// 拖拽卡片底边调整结束时间
    ResizeBottom {
        event: CalendarEvent,
        display_date: NaiveDate,
        target_end_min: u16,
    },
    /// 空白时间段按住拖拉创建自定义时长日程
    CreateTimed {
        date: NaiveDate,
        anchor_min: u16,
        current_min: u16,
    },
    /// 拖拽全天圆角胶囊左右换日期（或拖入右侧待办抽屉）
    MoveAllDay {
        event: CalendarEvent,
        /// 当前被抓取全天胶囊对应的起始渲染日期（兼容重复全天日程实例）
        display_date: NaiveDate,
        grab_day_offset: i64,
        target_start_date: NaiveDate,
        target_end_date: NaiveDate,
        hover_todo_drawer: bool,
    },
    /// 拖拽全天胶囊右边缘拉伸或缩短跨天数
    ResizeAllDayRight {
        event: CalendarEvent,
        display_date: NaiveDate,
        target_end_date: NaiveDate,
    },
    /// 月视图内拖拽移动日程条（跨日格改期，支持定时与全天跨天事件；移出月历区时 target_date 为 None；支持拖入右侧待办抽屉）
    MoveMonthEvent {
        event: CalendarEvent,
        origin_date: NaiveDate,
        target_date: Option<NaiveDate>,
        hover_todo_drawer: bool,
    },
    /// 从右侧 Todo 抽屉直接拖入时间网格或月历单元格落块
    ScheduleTodo {
        todo: TodoItem,
        hover_slot: Option<(NaiveDate, u16)>,
    },
    /// 按住星期/日期列头左右拖拽平滑平移日期视图（1:1 跟手平移 + 跨列无缝换日 + 临界阻尼磁吸）
    PanDays {
        clicked_day: NaiveDate,
        origin_anchor: NaiveDate,
        origin_selected: NaiveDate,
        col_w: f32,
        committed_steps: i64,
        pixel_offset: f32,
        is_screen_time: bool,
    },
}

#[derive(Clone, Debug)]
pub struct DragSession {
    pub origin_pos: Point<Pixels>,
    pub current_pos: Point<Pixels>,
    /// 超过 4px 死区后置为 true（拉伸手柄可提前 2px 激活）
    pub active: bool,
    /// 按住 Alt 键时切到 5 分钟精细磁吸
    pub fine_snap: bool,
    pub kind: DragKind,
}

impl DragSession {
    pub fn new(origin_pos: Point<Pixels>, fine_snap: bool, kind: DragKind) -> Self {
        Self {
            origin_pos,
            current_pos: origin_pos,
            active: false,
            fine_snap,
            kind,
        }
    }

    pub fn step_mins(&self) -> u16 {
        if self.fine_snap {
            SNAP_FINE_MINS
        } else {
            SNAP_DEFAULT_MINS
        }
    }

    pub fn threshold_px(&self) -> f32 {
        match self.kind {
            DragKind::ResizeTop { .. }
            | DragKind::ResizePrep { .. }
            | DragKind::ResizeBottom { .. }
            | DragKind::ResizeAllDayRight { .. } => 2.0,
            _ => DRAG_THRESHOLD_PX,
        }
    }

    pub fn update_pointer(&mut self, pos: Point<Pixels>, fine_snap: bool) {
        self.current_pos = pos;
        self.fine_snap = fine_snap;
        if !self.active {
            let dx = f32::from(pos.x - self.origin_pos.x);
            let dy = f32::from(pos.y - self.origin_pos.y);
            if (dx * dx + dy * dy).sqrt() >= self.threshold_px() {
                self.active = true;
            }
        }
    }

    /// 若正在拖拽定时或全天事件，返回原事件 ID（用于原位半透明残影）。
    pub fn dragged_event_id(&self) -> Option<&str> {
        if !self.active {
            return None;
        }
        match &self.kind {
            DragKind::MoveEvent { event, .. }
            | DragKind::ResizeTop { event, .. }
            | DragKind::ResizePrep { event, .. }
            | DragKind::ResizeBottom { event, .. }
            | DragKind::MoveAllDay { event, .. }
            | DragKind::ResizeAllDayRight { event, .. }
            | DragKind::MoveMonthEvent { event, .. } => Some(event.id.as_str()),
            _ => None,
        }
    }

    /// 若正在将日历日程拖入右侧已打开的待办抽屉，返回被拖拽的日程引用（供待办抽屉渲染 1:1 插入槽或原卡归位高亮）。
    pub fn hovering_todo_event(&self) -> Option<&CalendarEvent> {
        if !self.active {
            return None;
        }
        match &self.kind {
            DragKind::MoveEvent {
                event,
                hover_todo_drawer: true,
                ..
            }
            | DragKind::MoveAllDay {
                event,
                hover_todo_drawer: true,
                ..
            }
            | DragKind::MoveMonthEvent {
                event,
                hover_todo_drawer: true,
                ..
            } => Some(event),
            _ => None,
        }
    }

    /// 若正在跨天拖拽，返回目标列日期（用于列头极轻中性提示；同列拉伸/新建或悬停待办抽屉时不渲染列高亮）。
    pub fn target_day_highlight(&self) -> Option<NaiveDate> {
        if !self.active {
            return None;
        }
        match &self.kind {
            DragKind::MoveEvent {
                display_date,
                target_date,
                hover_todo_drawer: false,
                ..
            } if target_date != display_date => Some(*target_date),
            DragKind::MoveAllDay {
                target_start_date,
                hover_todo_drawer: false,
                ..
            } => Some(*target_start_date),
            DragKind::MoveMonthEvent {
                origin_date,
                target_date: Some(td),
                hover_todo_drawer: false,
                ..
            } if td != origin_date => Some(*td),
            DragKind::ScheduleTodo { hover_slot, .. } => hover_slot.map(|(d, _)| d),
            _ => None,
        }
    }

    /// 返回当前鼠标按住（含未过 4px 拖拽死区）的事件 ID，用于按压期锁定卡片颜色不闪烁。
    pub fn pressed_event_id(&self) -> Option<&str> {
        match &self.kind {
            DragKind::MoveEvent { event, .. }
            | DragKind::ResizeTop { event, .. }
            | DragKind::ResizePrep { event, .. }
            | DragKind::ResizeBottom { event, .. } => Some(event.id.as_str()),
            _ => None,
        }
    }

    /// 拖拽激活期间锁定全局指针样式，防止快速移出窄热区时鼠标闪烁。
    pub fn active_cursor(&self) -> Option<CursorStyle> {
        if !self.active {
            return None;
        }
        Some(match self.kind {
            DragKind::ResizeTop { .. }
            | DragKind::ResizePrep { .. }
            | DragKind::ResizeBottom { .. } => {
                CursorStyle::ResizeUpDown
            }
            DragKind::ResizeAllDayRight { .. } => CursorStyle::ResizeLeftRight,
            DragKind::CreateTimed { .. } => CursorStyle::Crosshair,
            DragKind::MoveEvent { .. }
            | DragKind::MoveAllDay { .. }
            | DragKind::MoveMonthEvent { .. }
            | DragKind::ScheduleTodo { .. }
            | DragKind::PanDays { .. } => CursorStyle::ClosedHand,
        })
    }

    /// 若正在按住星期行左右平移视图，返回当前的连续像素偏移。
    pub fn pan_pixel_offset(&self) -> Option<f32> {
        if !self.active {
            return None;
        }
        match self.kind {
            DragKind::PanDays { pixel_offset, .. } => Some(pixel_offset),
            _ => None,
        }
    }

    /// 是否需要开启滚动区边缘自动滚屏。
    pub fn supports_edge_autoscroll(&self) -> bool {
        self.active
            && matches!(
                self.kind,
                DragKind::MoveEvent { .. }
                    | DragKind::ResizeTop { .. }
                    | DragKind::ResizePrep { .. }
                    | DragKind::ResizeBottom { .. }
                    | DragKind::CreateTimed { .. }
                    | DragKind::ScheduleTodo { .. }
            )
    }
}
