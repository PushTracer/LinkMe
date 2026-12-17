package com.linkme.attended

import android.os.Bundle
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.compose.foundation.Canvas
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Locale
import kotlinx.coroutines.delay
import kotlin.math.sin

private val ink = Color(0xFF103D36)
private val accent = Color(0xFF006B56)
private val mint = Color(0xFFBAF79B)
private val paper = Color(0xFFF3F7F4)
private val red = Color(0xFFA63027)

private class Rehearsal {
    private val gate = Gate()
    var current by mutableStateOf(gate.snapshot())
        private set

    fun step(view: Gate.Snapshot, role: Int, event: Int) {
        if (view.state != current.state || view.generation != current.generation) return
        current = gate.apply(view.generation, role, event, SystemClock.elapsedRealtime())
    }
    fun reset(view: Gate.Snapshot) { current = gate.reset(view.generation) }
    fun tick() {
        val next = gate.tick(SystemClock.elapsedRealtime())
        if (next.state != current.state || next.remaining / 1000 != current.remaining / 1000) current = next
    }
    fun background() { current = gate.background(SystemClock.elapsedRealtime()) }
    fun dispose() { gate.close() }
}

class MainActivity : ComponentActivity() {
    private lateinit var model: Rehearsal
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        System.loadLibrary("linkme_session")
        model = Rehearsal()
        setContent {
            MaterialTheme(colorScheme = lightColorScheme(primary = accent, surface = Color.White, background = paper, onSurface = ink)) {
                Surface(Modifier.fillMaxSize(), color = paper) { MainPanel(model) }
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
        6 -> this("本次只展示合成图。离开应用即撤销授权。", "Synthetic image only. Leaving the app revokes access.")
        7 -> this("轻点图上任意位置做临时标记。停止展示会清除标记。", "Tap the image to mark a point briefly. Stopping clears the mark.")
        else -> this("本次授权不可恢复。重新开始需要双方再次核对。", "This authorization cannot resume. A new session requires both parties to confirm again.")
    }
}

@Composable private fun MainPanel(m: Rehearsal) {
    val view = m.current
    var english by rememberSaveable { mutableStateOf(Locale.getDefault().language != "zh") }
    val text = remember(english) { Copy(english) }
    LaunchedEffect(view.generation, view.active()) {
        while (view.active()) {
            delay(250)
            m.tick()
        }
    }
    BackHandler(enabled = view.active()) { m.step(view, Gate.HOST, Gate.END) }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
        val wide = maxWidth >= 760.dp && androidx.compose.ui.platform.LocalDensity.current.fontScale <= 1.4f
        val edge = if (wide) 34.dp else 20.dp
        Column(Modifier.fillMaxSize().padding(horizontal = edge)) {
            Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("LinkMe", Modifier.weight(1f), color = ink, fontWeight = FontWeight.Bold, fontSize = 22.sp)
                if (view.active()) {
                    TextButton({ m.step(view, Gate.HOST, Gate.END) }, Modifier.heightIn(min = 48.dp)) {
                        Text(text("结束", "End"), color = red)
                    }
                }
                TextButton({ english = !english }, Modifier.heightIn(min = 48.dp)) {
                    Text(if (english) "中文" else "EN")
                }
            }
            Column(Modifier.fillMaxWidth().weight(1f).verticalScroll(rememberScrollState()).padding(bottom = 20.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp)) {
                Surface(color = Color(0xFFDCEEE4), shape = RoundedCornerShape(14.dp)) {
                    Text(text("离线预演 · 无网络权限", "Offline rehearsal · No network permission"),
                        Modifier.padding(12.dp, 7.dp), color = ink, fontSize = 12.sp)
                }
                Text(text.title(view.state), Modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite },
                    fontSize = if (wide) 36.sp else 29.sp, lineHeight = if (wide) 45.sp else 37.sp, fontWeight = FontWeight.Bold, color = ink)
                Text(text.hint(view.state), color = Color(0xFF415F58), lineHeight = 24.sp)
                if (wide) Row(horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                    Box(Modifier.weight(1.2f)) { Preview(view, text) }
                    Box(Modifier.weight(1f)) { Actions(m, view, text) }
                } else {
                    Preview(view, text)
                    Actions(m, view, text)
                }
                HorizontalDivider(color = Color(0xFFD3E3D9))
                Text(text("不读取剪贴板、文件或系统画面。不需要输入密码，不会保存授权。",
                    "No clipboard, file or screen access. No password or saved consent."), color = Color(0xFF46665D), fontSize = 14.sp)
            }
        }
    }
}

@Composable private fun Preview(view: Gate.Snapshot, text: Copy) {
    Column(Modifier.fillMaxWidth().background(ink, RoundedCornerShape(22.dp)).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(13.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(if (view.state == 7) text("合成测试图", "Synthetic view") else text("本机协助预演", "Local rehearsal"),
                Modifier.weight(1f), color = mint, fontWeight = FontWeight.Bold)
            if (view.active()) {
                val seconds = (view.remaining + 999L) / 1000L
                Text(String.format(Locale.ROOT, "%02d:%02d", seconds / 60, seconds % 60), color = Color.White)
            }
        }
        if (view.state == 7) {
            key(view.generation) { Sample(text) }
        } else {
            Text(if (view.state >= 8) text("权限已关闭", "Access closed") else text("尚未展示画面", "Nothing shared"),
                color = Color.White, fontSize = 23.sp, lineHeight = 30.sp)
            Text(text("不采集真实屏幕", "No screen capture"), color = Color(0xFFBBD5CC))
        }
    }
}

@Composable private fun Sample(text: Copy) {
    var point by remember { mutableStateOf<Offset?>(null) }
    var serial by remember { mutableIntStateOf(0) }
    fun mark(location: Offset) { point = location; serial++ }
    LaunchedEffect(serial) {
        if (point != null) {
            delay(1600)
            point = null
        }
    }
    Canvas(Modifier.fillMaxWidth().heightIn(min = 84.dp).aspectRatio(2.3f)
        .semantics {
            contentDescription = text("合成折线图，仅限本次预演", "Synthetic chart for this rehearsal")
            onClick(label = text("临时标记中心", "Mark center briefly")) { mark(Offset(0.5f, 0.5f)); true }
        }.pointerInput(Unit) {
            detectTapGestures { at ->
                if (size.width > 0 && size.height > 0) mark(Offset((at.x / size.width).coerceIn(0f, 1f), (at.y / size.height).coerceIn(0f, 1f)))
            }
        }) {
        listOf(mint, Color(0xFF54C4A6), Color(0xFFF4D396)).forEachIndexed { j, color ->
            fun at(i: Int) = Offset(size.width * i / 100f, size.height * (0.5f + 0.27f * sin(i / 13f + j * 0.85f)))
            for (i in 1..100) drawLine(color, at(i-1), at(i), 3.dp.toPx())
        }
        point?.let { p ->
            val center = Offset(size.width * p.x, size.height * p.y)
            drawCircle(ink, 12.dp.toPx(), center, style = Stroke(width = 6.dp.toPx()))
            drawCircle(Color.White, 12.dp.toPx(), center, style = Stroke(width = 3.dp.toPx()))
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
            0 -> choice(text("分享者 · 创建演示邀请", "Sharer · Create invitation"), Gate.HOST, Gate.INVITE)
            1 -> choice(text("观看者 · 请求加入", "Viewer · Request to join"), Gate.VIEWER, Gate.JOIN)
            2 -> {
                choice(text("分享者 · 接受请求", "Sharer · Accept request"), Gate.HOST, Gate.ACCEPT)
                OutlinedButton({ m.step(view, Gate.HOST, Gate.DECLINE) }, button) { Text(text("拒绝这次请求", "Decline"), color = red) }
            }
            3, 4, 5 -> {
                if (view.state != 4) choice(text("分享者 · 确认一致", "Sharer · Confirm match"), Gate.HOST, Gate.HOST_OK)
                if (view.state != 5) choice(text("观看者 · 确认一致", "Viewer · Confirm match"), Gate.VIEWER, Gate.VIEWER_OK)
                OutlinedButton({ m.step(view, Gate.HOST, Gate.MISMATCH) }, button) { Text(text("不一致，断开", "Mismatch · Disconnect"), color = red) }
            }
            6 -> choice(text("分享者 · 展示测试图", "Sharer · Show test image"), Gate.HOST, Gate.START)
            7 -> choice(text("分享者 · 停止展示", "Sharer · Stop sharing"), Gate.HOST, Gate.PAUSE)
            else -> Button({ m.reset(view) }, button) { Text(text("重新开始", "Start over")) }
        }
    }
}
