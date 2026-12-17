package com.linkme.attended

import android.os.Bundle
import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import kotlin.math.sin

object Gate {
    init { System.loadLibrary("linkme_session") }
    external fun step(state: Int, actor: Int, event: Int): Int
}
private const val HOST = 0
private const val VIEWER = 1
private const val SYSTEM = 2

private val ink = Color(0xFF103D36)
private val accent = Color(0xFF006B56)
private val mint = Color(0xFFBAF79B)
private val paper = Color(0xFFF3F7F4)

private class Rehearsal {
    var state by mutableIntStateOf(0); private set
    var remains by mutableLongStateOf(0); private set
    private var expires = 0L
    fun reset() { state = 0; remains = 0; expires = 0 }
    fun tick() {
        val now = SystemClock.elapsedRealtime()
        if (state in 1..7 && now >= expires) step(SYSTEM, 9)
        remains = (expires - now).coerceAtLeast(0L)
    }
    fun step(who: Int, action: Int) {
        val now = SystemClock.elapsedRealtime()
        val timedOut = state in 1..7 && now >= expires
        val previous = state
        val next = if (timedOut) Gate.step(state, SYSTEM, 9) else Gate.step(state, who, action)
        if (next < 0) return
        state = next
        expires = when {
            next == 1 -> now + 120_000L
            next == 2 || next == 3 -> now + 60_000L
            next == 6 && previous != 7 -> now + 1_800_000L
            next >= 8 -> 0L
            else -> expires
        }
        remains = (expires - now).coerceAtLeast(0L)
    }
    fun background() { if (state in 1..7) step(SYSTEM, 11) }
}
class MainActivity : ComponentActivity() {
    private val model = Rehearsal()
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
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
}
private val headings = listOf("先确认，再分享", "已创建本机邀请", "有一条观看请求", "请双方核对", "等待观看者核对", "等待分享者核对", "已确认，尚未展示", "正在展示测试图", "会话已结束", "已拒绝请求", "本次授权已到期", "核对失败，已断开", "已中断，权限已撤销")
private val hints = listOf(
    "在这一台设备上依次扮演双方，体验授权和撤销。不会连接其他设备。",
    "实际会话只把一次性邀请码告诉你认识的人。这里不生成可用邀请码。",
    "收到请求不代表已经同意。拒绝后须重新发起。",
    "此处仅演示核对步骤。真实会话需要通过另一个可信渠道逐位比对。",
    "分享者已确认。观看者也确认前，不能展示测试图。",
    "观看者已确认。分享者也确认前，不能展示测试图。",
    "本次只允许展示合成画面。点击停止或离开应用即停止展示。",
    "完全由应用绘制，没有截取你的桌面。停止后仍可再次展示。"
)
@Composable private fun MainPanel(m: Rehearsal) {
    LaunchedEffect(m) { while (true) { m.tick(); delay(250) } }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
        val wide = maxWidth >= 760.dp
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(if (wide) 34.dp else 20.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("LinkMe", color = ink, fontWeight = FontWeight.Bold, fontSize = 24.sp)
                Spacer(Modifier.weight(1f))
                Surface(color = Color(0xFFDCEEE4), shape = RoundedCornerShape(14.dp)) {
                    Text("离线预演 · 无网络权限", Modifier.padding(12.dp, 7.dp), color = ink, fontSize = 12.sp)
                }
            }
            Text(headings[m.state], fontSize = if (wide) 38.sp else 31.sp, fontWeight = FontWeight.Bold, color = ink)
            Text(hints.getOrElse(m.state) { "本次授权不可恢复，重新开始需要双方再次核对。" }, color = Color(0xFF415F58), lineHeight = 24.sp)
            if (wide) Row(horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                Box(Modifier.weight(1.2f)) { Preview(m) }
                Box(Modifier.weight(1f)) { Actions(m) }
            } else { Preview(m); Actions(m) }
            HorizontalDivider(color = Color(0xFFD3E3D9))
            Text("本机不会读取剪贴板、文件或系统界面。不需要输入密码，也不会保存授权。", color = Color(0xFF46665D), fontSize = 14.sp)
        }
    }
}
@Composable private fun Preview(m: Rehearsal) {
    Column(Modifier.fillMaxWidth().background(ink, RoundedCornerShape(22.dp)).padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(13.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(if (m.state == 7) "合成测试图" else "本机协助预演", color = mint, fontWeight = FontWeight.Bold)
            Spacer(Modifier.weight(1f))
            if (m.state in 1..7) Text("剩余 " + (m.remains + 999) / 1000 + " 秒", color = Color.White)
        }
        if (m.state == 7) Canvas(Modifier.fillMaxWidth().aspectRatio(2.45f)) {
            listOf(mint, Color(0xFF54C4A6), Color(0xFFF4D396)).forEachIndexed { j, color ->
                fun point(i: Int) = Offset(size.width * i / 100f, size.height * (0.5f + 0.27f * sin(i / 13f + j * 0.85f)))
                for (i in 1..100) drawLine(color, point(i-1), point(i), 3.dp.toPx())
            }
        } else {
            Text(if (m.state >= 8) "权限已关闭" else "尚未展示画面", color = Color.White, fontSize = 24.sp)
            Text("不采集真实屏幕", color = Color(0xFFBBD5CC))
        }
    }
}
@Composable private fun Actions(m: Rehearsal) {
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        @Composable fun choice(text: String, who: Int, action: Int) {
            Button({ m.step(who, action) }, modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp), shape = RoundedCornerShape(14.dp)) { Text(text, fontSize = 16.sp) }
        }
        when (m.state) {
            0 -> choice("分享者 · 创建演示邀请", HOST, 0)
            1 -> choice("观看者 · 请求加入", VIEWER, 1)
            2 -> choice("分享者 · 接受请求", HOST, 2)
            3, 4, 5 -> {
                if (m.state != 4) choice("分享者 · 确认一致", HOST, 3)
                if (m.state != 5) choice("观看者 · 确认一致", VIEWER, 4)
                OutlinedButton({ m.step(HOST, 10) }, Modifier.fillMaxWidth()) { Text("不一致，断开") }
            }
            6 -> choice("分享者 · 展示测试图", HOST, 5)
            7 -> choice("分享者 · 停止展示", HOST, 6)
            else -> Button({ m.reset() }, Modifier.fillMaxWidth()) { Text("重新开始") }
        }
        if (m.state in 1..7) {
            val request = m.state == 2
            TextButton({ m.step(HOST, if (request) 8 else 7) }, Modifier.fillMaxWidth()) {
                Text(if (request) "拒绝这次请求" else "结束本次预演", color = Color(0xFFA63027))
            }
        }
    }
}
