package com.linkme.attended

import android.os.Bundle
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale
import kotlinx.coroutines.delay
import kotlin.math.sin
import kotlin.math.roundToInt

private val panel = Color(0xFF103D36)
private val mint = Color(0xFFBAF79B)
private val light = lightColorScheme(
    primary = Color(0xFF006B56), onPrimary = Color.White,
    background = Color(0xFFF3F7F4), onBackground = panel,
    surface = Color.White, onSurface = panel,
    surfaceVariant = Color(0xFFDCEEE4), onSurfaceVariant = Color(0xFF365A51),
    error = Color(0xFFA63027), outline = Color(0xFF72958A), outlineVariant = Color(0xFFD0E2D8)
)
private val dark = darkColorScheme(
    primary = Color(0xFF83E6BF), onPrimary = Color(0xFF053B30),
    background = Color(0xFF0B1916), onBackground = Color(0xFFEBF7F0),
    surface = Color(0xFF102820), onSurface = Color(0xFFEBF7F0),
    surfaceVariant = Color(0xFF1C3830), onSurfaceVariant = Color(0xFFC1D9D0),
    error = Color(0xFFFFB5A9), outline = Color(0xFF6F9288), outlineVariant = Color(0xFF29463D)
)

private class Rehearsal {
    private val gate = Gate()
    var current by mutableStateOf(gate.snapshot())
        private set

    var mark by mutableStateOf(ChartMark.EMPTY)
        private set

    fun step(view: Gate.Snapshot, role: Int, event: Int) {
        val now = SystemClock.elapsedRealtime()
        current = gate.action(view, role, event, now)
        mark = mark.at(current, now)
    }

    fun box(view: Gate.Snapshot, shown: ChartMark) {
        val now = SystemClock.elapsedRealtime()
        current = gate.tick(now)
        if (shown === mark) mark = mark.toggle(view, current, now)
    }

    fun tap(view: Gate.Snapshot, shown: ChartMark, x: Int, y: Int) {
        val now = SystemClock.elapsedRealtime()
        current = gate.tick(now)
        if (shown === mark) mark = mark.tap(view, current, now, x, y)
    }
    fun practice(view: Gate.Snapshot) { current = gate.practiceMismatch(view, SystemClock.elapsedRealtime()) }
    fun displayed(view: Gate.Snapshot) { current = gate.previewDisplayed(view, SystemClock.elapsedRealtime()) }
    fun hidden(view: Gate.Snapshot) { current = gate.previewHidden(view, SystemClock.elapsedRealtime()) }
    fun reset(view: Gate.Snapshot) { current = gate.reset(view.generation) }
    fun preview(view: Gate.Snapshot) { current = gate.preview(view, SystemClock.elapsedRealtime()) }
    fun cancel(view: Gate.Snapshot) { current = gate.cancel(view, SystemClock.elapsedRealtime()) }
    fun confirm(view: Gate.Snapshot) { current = gate.confirm(view, SystemClock.elapsedRealtime()) }
    fun tick() {
        val now = SystemClock.elapsedRealtime()
        val next = gate.tick(now)
        mark = mark.at(next, now)
        if (next.viewEpoch != current.viewEpoch || next.canConfirm != current.canConfirm
            || seconds(next.remaining) != seconds(current.remaining)
            || seconds(next.previewRemaining) != seconds(current.previewRemaining)) current = next
    }
    fun background() {
        mark = ChartMark.EMPTY
        current = gate.background(SystemClock.elapsedRealtime())
    }
    fun dispose() { gate.close() }
}

private fun seconds(ms: Long) = (ms + 999L) / 1000L

class MainActivity : ComponentActivity() {
    private lateinit var model: Rehearsal
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        System.loadLibrary("linkme_session")
        model = Rehearsal()
        setContent {
            MaterialTheme(colorScheme = if (isSystemInDarkTheme()) dark else light) {
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    MainPanel(model)
                }
            }
        }
    }
    override fun onPause() {
        model.background()
        super.onPause()
    }
    override fun onDestroy() {
        model.dispose()
        super.onDestroy()
    }
}

// Only a presentation preference can survive recreation, never a session.
private class Copy(private val en: Boolean) {
    operator fun invoke(zh: String, english: String) = if (en) english else zh
    fun title(state: Int) = when (state) {
        0 -> this("先确认，再分享", "Verify before sharing")
        1 -> this("已创建本机邀请", "Invitation ready")
        2 -> this("有一条观看请求", "View request")
        3 -> this("请双方核对", "Check both sides")
        4 -> this("等待观看者核对", "Waiting for the viewer")
        5 -> this("等待分享者核对", "Waiting for the sharer")
        6 -> this("已确认，尚未展示", "Verified. Nothing shared.")
        7 -> this("正在展示测试图", "Synthetic view")
        8 -> this("会话已结束", "Session ended")
        9 -> this("已拒绝请求", "Request declined")
        10 -> this("本次授权已到期", "Authorization expired")
        11 -> this("核对失败，已断开", "Mismatch. Disconnected.")
        else -> this("已中断，权限已撤销", "Disconnected. Access revoked.")
    }
    fun hint(state: Int) = when (state) {
        0 -> this("在这台设备上依次扮演双方，体验授权和撤销。不会连接其他设备。", "Rehearse both roles on this device. No connection to another device.")
        1 -> this("这里没有可转发的邀请码。实际协助时只向认识的人发出邀请。", "There is no invitation to send. In a real session, invite people you know.")
        2 -> this("接受只进入核对步骤。拒绝后须重新发起。", "Accepting only starts verification. Declining closes this request.")
        3 -> this("这里仅演示核对步骤。实际会话需要通过另一个可信渠道逐位比对。", "This is a rehearsal. In a real session, compare every digit using another trusted channel.")
        4, 5 -> this("只有一方确认时，仍不能展示测试图。", "One confirmation is not enough to share a view.")
        6 -> this("先看本地预览。确认展示前，观看者看不到图像。", "Review the sample privately. The viewer sees nothing until you confirm.")
        7 -> this("轻点图上任意位置做临时标记。停止展示会清除标记。", "Tap the chart to leave a brief mark. Stopping clears it.")
        11 -> this("只要有一位数字不同就不要继续。此次演练已断开，没有展示画面。", "Stop if even one digit differs. This exercise ended without sharing a picture.")
        else -> this("本次授权不可恢复。重新开始需要双方再次核对。", "This authorization cannot resume. A new session requires both parties to confirm again.")
    }
}

@Composable private fun MainPanel(m: Rehearsal) {
    val view = m.current
    var english by rememberSaveable { mutableStateOf(Locale.getDefault().language != "zh") }
    val text = remember(english) { Copy(english) }
    val colors = MaterialTheme.colorScheme
    val stage = when (view.state) {
        1, 2 -> 1
        3, 4, 5 -> 2
        6 -> 3
        7 -> 4
        else -> 0
    }
    val stageLabel = when (stage) {
        1 -> text("邀请", "Invite")
        2 -> text("核对", "Compare")
        3 -> text("预览", "Preview")
        else -> text("展示", "Show")
    }
    val title = when {
        view.previewing() -> text("先看看，只有你可见", "Only you can see this")
        view.previewTimedOut -> text("本地预览已关闭", "Private preview closed")
        else -> text.title(view.state)
    }
    val hint = when {
        view.previewing() -> text("这是合成测试图。确认后观看者才可见，取消不会发送。", "This is a synthetic chart. Confirm to show it or discard it without sharing.")
        view.previewTimedOut -> text("未在 30 秒内确认，测试图没有展示。可重新预览。", "No confirmation within 30 seconds. Nothing was shared. Preview again if needed.")
        else -> text.hint(view.state)
    }
    LaunchedEffect(view.generation, view.active()) {
        while (view.active()) {
            delay(250)
            m.tick()
        }
    }
    BackHandler(enabled = view.active()) {
        when {
            view.previewing() -> m.cancel(view)
            view.viewerVisible() -> m.step(view, Gate.HOST, Gate.PAUSE)
            else -> m.step(view, Gate.HOST, Gate.END)
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding(), contentAlignment = Alignment.TopCenter) {
        val wide = maxWidth >= 680.dp && androidx.compose.ui.platform.LocalDensity.current.fontScale <= 1.4f
        val compact = maxHeight < 520.dp
        val edge = if (wide) 32.dp else 18.dp
        val scroll = key(view.viewEpoch) { rememberScrollState() }
        Column(Modifier.widthIn(max = 1080.dp).fillMaxSize().padding(horizontal = edge)) {
            Row(Modifier.fillMaxWidth().padding(vertical = if (compact) 0.dp else 5.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Text("LinkMe", Modifier.weight(1f), color = colors.onBackground, fontWeight = FontWeight.Bold,
                    fontSize = 22.sp, maxLines = 1)
                if (view.active()) {
                    TextButton({ m.step(view, Gate.HOST, Gate.END) }, Modifier.heightIn(min = 48.dp)) {
                        Text(text("结束", "End"), color = colors.error)
                    }
                }
                TextButton({ english = !english }, Modifier.heightIn(min = 48.dp)) {
                    Text(if (english) "中文" else "EN")
                }
            }
            Column(Modifier.fillMaxWidth().weight(1f).verticalScroll(scroll).padding(bottom = 24.dp),
                verticalArrangement = Arrangement.spacedBy(if (compact) 10.dp else 14.dp)) {
                if (view.active()) {
                    Row(Modifier.fillMaxWidth().semantics {
                        contentDescription = text("第 $stage 步，共四步：$stageLabel", "Step $stage of 4: $stageLabel")
                    }, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        repeat(4) { i ->
                            Box(Modifier.weight(1f).height(4.dp).background(
                                if (i < stage) colors.primary else colors.outlineVariant, RoundedCornerShape(3.dp)))
                        }
                    }
                }
                if (!compact || !view.active()) {
                    Surface(color = colors.surfaceVariant, shape = RoundedCornerShape(14.dp)) {
                        Text(if (view.active()) text("$stage/4 · $stageLabel · 离线预演", "$stage/4 · $stageLabel · Offline")
                            else text("离线预演 · 无网络权限", "Offline rehearsal · No network permission"),
                            Modifier.padding(12.dp, 6.dp), color = colors.onSurfaceVariant, fontSize = 12.sp)
                    }
                }
                Text(title, Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
                    fontSize = if (wide && !compact) 36.sp else 27.sp,
                    lineHeight = if (wide && !compact) 44.sp else 34.sp,
                    fontWeight = FontWeight.Bold, color = colors.onBackground)
                if (wide) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                        Box(Modifier.weight(1.12f)) { Preview(m, view, text) }
                        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text(hint, color = colors.onSurfaceVariant, lineHeight = 22.sp)
                            Actions(m, view, text)
                        }
                    }
                } else {
                    Text(hint, color = colors.onSurfaceVariant, lineHeight = 22.sp)
                    Preview(m, view, text)
                    Actions(m, view, text)
                }
                HorizontalDivider(color = colors.outlineVariant)
                Text(text("离开前台即撤销。不读取屏幕、剪贴板或文件，不保存本次授权。",
                    "Leaving the app revokes access. No screen, clipboard or file access. No saved consent."),
                    color = colors.onSurfaceVariant, fontSize = 14.sp, lineHeight = 21.sp)
            }
        }
    }
}

@Composable private fun Preview(m: Rehearsal, view: Gate.Snapshot, text: Copy) {
    Column(Modifier.fillMaxWidth().background(panel, RoundedCornerShape(22.dp)).padding(18.dp),
        verticalArrangement = Arrangement.spacedBy(11.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            val status = when {
                view.previewing() -> text("本地预览", "Private draft")
                view.viewerVisible() -> text("已展示 · 合成测试图", "Sharing · Synthetic chart")
                else -> text("本机协助预演", "Local rehearsal")
            }
            Text(status, Modifier.weight(1f), color = mint, fontWeight = FontWeight.Bold)
            if (view.active()) {
                val left = seconds(if (view.previewing()) view.previewRemaining else view.remaining)
                Text(String.format(Locale.ROOT, "%02d:%02d", left / 60, left % 60), color = Color.White)
            }
        }
        if (view.previewing() || view.viewerVisible()) {
            key(view.generation, view.viewEpoch) {
                Sample(m, view, text)
            }
            if (view.viewerVisible()) {
                val mark = m.mark
                val instructions = when (mark.phase) {
                    ChartMark.Phase.FIRST -> text("点选第一个角，20 秒内完成", "Choose the first corner. Finish within 20 seconds.")
                    ChartMark.Phase.SECOND -> text("已选一个角，再点对角", "Choose the opposite corner")
                    ChartMark.Phase.TOO_SMALL -> text("区域过小，再选远些的对角", "Too small. Choose a farther corner.")
                    ChartMark.Phase.OUTLINE -> text("区域已标出，4 秒后消失", "Highlighted for 4 seconds")
                    else -> text("观看者可见 · 仅能标记", "Viewer sees chart · Marks only")
                }
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(instructions, Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                        color = Color(0xFFC5E4D9), fontSize = 13.sp, lineHeight = 18.sp)
                    TextButton({ m.box(view, mark) }, Modifier.heightIn(min = 48.dp),
                        colors = ButtonDefaults.textButtonColors(contentColor = mint)) {
                        Text(if (mark.drafting()) text("取消框选", "Cancel") else text("临时框选", "Highlight"))
                    }
                }
            } else {
                Text(text("观看者不可见 · 到时关闭预览", "Hidden from viewer · Auto-discard"),
                    color = Color(0xFFC5E4D9), fontSize = 13.sp, lineHeight = 18.sp)
            }
        } else if (view.state in 3..5 && view.example != null) {
            val sample = view.example
            Text(text("分享者    ", "Sharer    ") + sample.sharer, color = Color.White, fontSize = 18.sp)
            Text(text("观看者    ", "Viewer    ") + sample.viewer, color = Color.White, fontSize = 18.sp)
            Text(text("示例数字 · 不能加入会话", "Example numbers · Not a join code"), color = Color(0xFFC5E4D9),
                fontSize = 13.sp, lineHeight = 18.sp)
        } else {
            Text(if (view.state >= 8) text("权限已关闭", "Access closed") else text("尚未展示画面", "Nothing shared"),
                color = Color.White, fontSize = 23.sp, lineHeight = 30.sp)
            Text(text("不采集真实屏幕", "No screen capture"), color = Color(0xFFC5E4D9))
        }
    }
}

@Composable private fun Sample(m: Rehearsal, view: Gate.Snapshot, text: Copy) {
    val interactive = view.viewerVisible()
    val mark = if (interactive) m.mark else ChartMark.EMPTY
    var inView by remember { mutableStateOf(false) }
    LaunchedEffect(inView, interactive) {
        if (!interactive && inView) {
            // Wait for the chart layout and a frame boundary before starting
            // the review interval. The gate separately checks its generation.
            withFrameNanos { }
            withFrameNanos { }
            m.displayed(view)
        } else if (!interactive) {
            m.hidden(view)
        }
    }
    val marker = if (interactive) Modifier.pointerInput(mark) {
        detectTapGestures { at ->
            if (size.width > 0 && size.height > 0 && at.x in 0f..size.width.toFloat()
                    && at.y in 0f..size.height.toFloat()) {
                m.tap(view, mark, (1000f * at.x / size.width).roundToInt(),
                    (1000f * at.y / size.height).roundToInt())
            }
        }
    } else Modifier
    Canvas(Modifier.fillMaxWidth().heightIn(min = 80.dp).aspectRatio(2.85f)
        .onGloballyPositioned { slot ->
            val visible = slot.boundsInWindow()
            inView = slot.size.width > 0 && slot.size.height > 0 &&
                visible.width >= slot.size.width * 0.6f && visible.height >= slot.size.height * 0.5f
        }
        .semantics {
            contentDescription = text("合成折线图，仅限本次预演", "Synthetic chart for this rehearsal")
            if (interactive) {
                val action = when {
                    mark.phase == ChartMark.Phase.FIRST -> text("选取左上角", "Select upper-left corner")
                    mark.drafting() -> text("选择对角完成框选", "Choose opposite corner")
                    else -> text("临时标记中心", "Mark center briefly")
                }
                onClick(label = action) {
                    when {
                        mark.phase == ChartMark.Phase.FIRST -> m.tap(view, mark, 250, 250)
                        mark.drafting() -> m.tap(view, mark, if (mark.x < 500) 750 else 250, if (mark.y < 500) 750 else 250)
                        else -> m.tap(view, mark, 500, 500)
                    }
                    true
                }
            }
        }.then(marker)) {
        for (i in 1..3) {
            val y = size.height * i / 4f
            drawLine(Color(0xFF23574C), Offset(0f, y), Offset(size.width, y), 1.dp.toPx())
        }
        listOf(mint, Color(0xFF54C4A6), Color(0xFFF4D396)).forEachIndexed { j, color ->
            fun at(i: Int) = Offset(size.width * i / 100f, size.height * (0.5f + 0.27f * sin(i / 13f + j * 0.85f)))
            val curve = Path().apply {
                moveTo(0f, at(0).y)
                for (i in 1..100) {
                    val p = at(i)
                    lineTo(p.x, p.y)
                }
            }
            drawPath(curve, color, style = Stroke(width = 2.5.dp.toPx()))
        }
        val origin = Offset(size.width * mark.x / 1000f, size.height * mark.y / 1000f)
        if (mark.phase == ChartMark.Phase.OUTLINE) {
            val area = Size(size.width * (mark.right - mark.x) / 1000f,
                size.height * (mark.bottom - mark.y) / 1000f)
            drawRect(panel, origin, area, style = Stroke(width = 5.dp.toPx()))
            drawRect(mint, origin, area, style = Stroke(width = 2.dp.toPx()))
        } else if (mark.phase == ChartMark.Phase.POINT || mark.phase == ChartMark.Phase.SECOND ||
                mark.phase == ChartMark.Phase.TOO_SMALL) {
            val ink = if (mark.drafting()) Color(0xFFFFDA8B) else Color.White
            drawCircle(panel, 11.dp.toPx(), origin, style = Stroke(width = 6.dp.toPx()))
            drawCircle(ink, 11.dp.toPx(), origin, style = Stroke(width = 3.dp.toPx()))
        }
    }
}

@Composable private fun Actions(m: Rehearsal, view: Gate.Snapshot, text: Copy) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        val button = Modifier.fillMaxWidth().heightIn(min = 52.dp)
        @Composable fun choice(caption: String, role: Int, action: Int) {
            Button({ m.step(view, role, action) }, modifier = button, shape = RoundedCornerShape(14.dp)) {
                Text(caption, fontSize = 16.sp)
            }
        }
        when (view.state) {
            0 -> {
                choice(text("分享者 · 创建演示邀请", "Sharer · Create invitation"), Gate.HOST, Gate.INVITE)
                OutlinedButton({ m.practice(view) }, button, shape = RoundedCornerShape(14.dp)) {
                    Text(text("演练数字不一致", "Practice a mismatch"))
                }
            }
            1 -> choice(text("观看者 · 请求加入", "Viewer · Request to join"), Gate.VIEWER, Gate.JOIN)
            2 -> {
                choice(text("分享者 · 接受请求", "Sharer · Accept request"), Gate.HOST, Gate.ACCEPT)
                OutlinedButton({ m.step(view, Gate.HOST, Gate.DECLINE) }, button, shape = RoundedCornerShape(14.dp)) { Text(text("拒绝这次请求", "Decline"), color = MaterialTheme.colorScheme.error) }
            }
            3, 4, 5 -> {
                if (view.state != 4) choice(text("分享者 · 确认一致", "Sharer · Confirm match"), Gate.HOST, Gate.HOST_OK)
                if (view.state != 5) choice(text("观看者 · 确认一致", "Viewer · Confirm match"), Gate.VIEWER, Gate.VIEWER_OK)
                OutlinedButton({ m.step(view, Gate.HOST, Gate.MISMATCH) }, button, shape = RoundedCornerShape(14.dp)) { Text(text("不一致，断开", "Mismatch · Disconnect"), color = MaterialTheme.colorScheme.error) }
            }
            6 -> {
                if (view.previewing()) {
                    Button({ m.confirm(view) }, button, enabled = view.canConfirm, shape = RoundedCornerShape(14.dp)) {
                        Text(if (view.canConfirm) text("确认展示测试图", "Confirm and show chart")
                            else text("请先核对预览画面", "Review the chart first"), fontSize = 16.sp)
                    }
                    OutlinedButton({ m.cancel(view) }, button, shape = RoundedCornerShape(14.dp)) {
                        Text(text("取消预览", "Discard preview"))
                    }
                } else {
                    Button({ m.preview(view) }, button, shape = RoundedCornerShape(14.dp)) {
                        Text(text("预览测试图", "Preview test chart"), fontSize = 16.sp)
                    }
                }
            }
            7 -> choice(text("分享者 · 停止展示", "Sharer · Stop sharing"), Gate.HOST, Gate.PAUSE)
            else -> Button({ m.reset(view) }, button, shape = RoundedCornerShape(14.dp)) { Text(text("重新开始", "Start over")) }
        }
    }
}
