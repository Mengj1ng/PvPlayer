// SPDX-License-Identifier: GPL-3.0-only
// Adapted by PvPlayer from Shadetail/HDRScopes v1.0.7 src/main.cpp.
// Retain scopes, layout, overlays and controls. Exclude capture and updates.
#include "util/Common.h"
#include "util/Settings.h"
#include "util/Format.h"
#include "util/UiReset.h"
#include "util/UiFonts.h"
#include "capture/PixelProbe.h"
#include "compute/Blur.h"
#include "compute/PeakMeter.h"
#include "scope/ScopePanel.h"
#include "scope/ScopeFactory.h"
#include "imgui.h"
#include "backends/imgui_impl_dx11.h"
#include <d3d11.h>
#include <algorithm>
#include <cmath>
#include <cstring>
// Scope-type picker (the four implemented scopes).
static const ScopeType kScopeOrder[4] = { ScopeType::Waveform, ScopeType::Histogram, ScopeType::Vectorscope, ScopeType::CIE };
static const char** scopeLabels(){static const char* names[4];
const char* values[4] = { pvText("波形","Waveform","波形","파형"), pvText("直方图","Histogram","ヒストグラム","히스토그램"), pvText("矢量图","Vectorscope","ベクトル","벡터스코프"), pvText("CIE 色度图","CIE Chromaticity","CIE 色度図","CIE 색도") };
for(int i=0;i<4;++i) names[i]=values[i];return names;
}

// Width that fits the combo's current selection (preview text + arrow), so the
// floating pickers only cover as much of the scope as they need. The open
// popup still auto-sizes to the longest entry.
static float ScopeComboWidth(ScopeType st) {
    const char* name = scopeLabels()[0];
    for (int i = 0; i < 4; ++i) if (kScopeOrder[i] == st) name = scopeLabels()[i];
    return ImGui::CalcTextSize(name).x + ImGui::GetStyle().FramePadding.x * 2.0f + ImGui::GetFrameHeight();
}

static bool ScopeCombo(const char* id, ScopeType& st, bool fitWidth = false) {
    int cur = 0;
    for (int i = 0; i < 4; ++i) if (kScopeOrder[i] == st) cur = i;
    if (fitWidth) ImGui::SetNextItemWidth(ScopeComboWidth(st));
    if (ImGui::Combo(id, &cur, scopeLabels(), 4)) { st = kScopeOrder[cur]; return true; }
    return false;
}
Blur          g_blur;
PixelProbe    g_probe;
PeakMeter     g_peaks;
Settings      g_set;
ScopePanel    g_panels[4];
int           g_lastCropW = 0, g_lastCropH = 0; // for the quality readout
bool          g_showControls = false;
float         g_sdrWhiteNits = 200.0f;    // captured monitor (scope math)
float         g_ctrlAlpha = 1.0f;         // floating-controls fade (1 = fully visible)
bool g_controlsRescale=true;
static void ApplyUiScale(float s,bool large=false) {
    UiScale() = s;
    BuildUiFonts(ImGui::GetIO(), s,large?16.f:14.f);
    ImGui_ImplDX11_InvalidateDeviceObjects();  // font atlas re-uploads next frame

    // Fresh style then scale: ScaleAllSizes compounds, so never rescale in place.
    ImGuiStyle st;
    ImGui::StyleColorsDark(&st);
    // Tooltips only appear once the mouse has been parked on a control for a
    // moment, so they never flash by during ordinary use.
    st.HoverFlagsForTooltipMouse = ImGuiHoveredFlags_Stationary | ImGuiHoveredFlags_DelayNormal;
    st.HoverDelayNormal = 0.55f;
    st.HoverStationaryDelay = 0.25f;
    st.FrameRounding=5.f; st.PopupRounding=6.f; st.WindowRounding=8.f;
    st.Colors[ImGuiCol_Text]=ImVec4(.89f,.92f,.94f,1);
    st.Colors[ImGuiCol_CheckMark]=ImVec4(.28f,.52f,.95f,1);
    st.Colors[ImGuiCol_Header]=ImVec4(.04f,.15f,.35f,1);
    st.Colors[ImGuiCol_HeaderHovered]=ImVec4(.07f,.19f,.4f,1);
    st.Colors[ImGuiCol_SliderGrab]=ImVec4(.28f,.52f,.95f,1);
    st.FrameRounding=3.f; st.PopupRounding=6.f; st.GrabRounding=3.f;
    st.FrameBorderSize=st.PopupBorderSize=0;
    st.Colors[ImGuiCol_WindowBg]=ImVec4(.070f,.084f,.108f,.99f);
    st.Colors[ImGuiCol_PopupBg]=ImVec4(.100f,.122f,.157f,.99f);
    st.Colors[ImGuiCol_Border]=ImVec4(.17f,.20f,.25f,1);
    st.Colors[ImGuiCol_Button]=st.Colors[ImGuiCol_FrameBg]=ImVec4(.13f,.16f,.21f,1);
    st.Colors[ImGuiCol_ButtonHovered]=st.Colors[ImGuiCol_FrameBgHovered]=ImVec4(.16f,.26f,.40f,1);
    st.Colors[ImGuiCol_ButtonActive]=st.Colors[ImGuiCol_FrameBgActive]=ImVec4(.067f,.243f,.463f,1);
    st.Colors[ImGuiCol_SliderGrab]=st.Colors[ImGuiCol_CheckMark]=ImVec4(.54f,.73f,.98f,1);
    st.ScaleAllSizes(s);
    ImGui::GetStyle() = st;
    g_controlsRescale = true;  // ImGuiCond_FirstUseEver won't re-size it, so we do
}
static void DrawControlsWindow(float btnX, float btnY) {
    if (!g_showControls) return;
    const float u = UiScale();
    const float w = std::min(380.0f * u,ImGui::GetIO().DisplaySize.x-12);
    // After a DPI change, snap the popup to the newly scaled size once
    // (FirstUseEver would leave it at the old-scale dimensions forever). Clamp
    // the height so a high scale in a small window can't push it off-screen.
    const float maxH = ImGui::GetMainViewport()->WorkSize.y - (btnY - ImGui::GetMainViewport()->WorkPos.y) - 12 * u;
    ImGui::SetNextWindowSize(ImVec2(w, std::min(760 * u, maxH)),
                             g_controlsRescale ? ImGuiCond_Always : ImGuiCond_FirstUseEver);
    g_controlsRescale = false;
    // Appear just under the Controls button (right-aligned to it) each time it opens.
    ImGui::SetNextWindowPos(ImVec2(btnX + 60.0f * u - w, btnY), ImGuiCond_Appearing);
    if (!ImGui::Begin(pvText("控制","Controls","設定","설정"), &g_showControls)) { ImGui::End(); return; }

    // Warm amber for the category headers/expanders — distinct from the blue
    // input widgets so section titles read clearly instead of blending in.
    ImGui::PushStyleColor(ImGuiCol_Header,        ImVec4(0.01f, 0.05f, 0.18f, 1.0f));
    ImGui::PushStyleColor(ImGuiCol_HeaderHovered, ImVec4(0.03f, 0.12f, 0.28f, 1.0f));
    ImGui::PushStyleColor(ImGuiCol_HeaderActive,  ImVec4(0.06f, 0.18f, 0.36f, 1.0f));


    if (ImGui::CollapsingHeader(pvText("质量与显示","Quality & display","画質と表示","품질 및 표시"), ImGuiTreeNodeFlags_DefaultOpen)) {
        // Continuous quality: 1 = per pixel (default), higher = downsample the
        // source sampling by that factor (for weaker GPUs).
        char qfmt[48];
        if (g_set.perPixelQuality()) snprintf(qfmt, sizeof(qfmt), "%s", pvText("逐像素","per pixel","全画素","픽셀 단위"));
        else snprintf(qfmt, sizeof(qfmt), pvText("分辨率 1/%.2f","1/%.2f resolution","解像度 1/%.2f","해상도 1/%.2f"), g_set.qualityDownsample);
        ImGui::SetNextItemWidth(160 * u);
        if (ImGui::SliderFloat(pvText("采样精度","Quality","サンプリング精度","샘플링 품질"), &g_set.qualityDownsample, 1.0f, 8.0f, qfmt, ImGuiSliderFlags_Logarithmic))
            g_set.qualityDownsample = std::clamp(g_set.qualityDownsample, 1.0f, 8.0f);
        UiReset(g_set.qualityDownsample, UiDefaults().qualityDownsample);
        UiTip(pvText("逐像素覆盖完整画面。降低精度可减少 GPU 负载，但可能遗漏单像素峰值。","How densely the source is sampled. Per pixel reads every captured pixel; "
              "lower quality samples a coarser grid - much cheaper on weak GPUs, at the "
              "cost of missing isolated single-pixel values.","全画素以外では負荷が下がりますが、細いピークを見落とすことがあります。","품질을 낮추면 GPU 부하는 줄지만 미세한 피크를 놓칠 수 있습니다."));
        if (!g_set.perPixelQuality() && g_lastCropW > 0) {
            ImGui::SameLine();
            ImGui::TextDisabled("%dx%d", std::max(1, (int)std::lround(g_lastCropW / g_set.qualityDownsample)),
                                         std::max(1, (int)std::lround(g_lastCropH / g_set.qualityDownsample)));
        }
        if (!g_set.perPixelQuality()) { // sampling is 1:1 at per-pixel, filter is a no-op
            ImGui::Checkbox(pvText("双线性降采样","Bilinear source downsample","バイリニア縮小","이중 선형 다운샘플링"), &g_set.bilinearDownsample);
            UiReset(g_set.bilinearDownsample, UiDefaults().bilinearDownsample);
            UiTip(pvText("缩小时平均相邻像素，降低采样噪声。","Average neighboring pixels when sampling below per-pixel quality, "
                  "instead of picking one. Suppresses sampling noise, but blends values "
                  "so outliers read slightly softer.","縮小時に隣接画素を平均します。","축소 시 이웃 픽셀을 평균합니다."));
        }
        const char* ss[] = { pvText("关闭","Off","オフ","끔"), "2x", "4x" };
        int ssi = g_set.renderSupersample <= 1 ? 0 : (g_set.renderSupersample >= 4 ? 2 : 1);
        ImGui::SetNextItemWidth(160 * u);
        if (ImGui::Combo(pvText("超采样抗锯齿","Anti-alias (supersample)","スーパーサンプリング","슈퍼샘플링"), &ssi, ss, 3)) g_set.renderSupersample = ssi == 0 ? 1 : (ssi == 1 ? 2 : 4);
        UiReset(g_set.renderSupersample, UiDefaults().renderSupersample);
        UiTip(pvText("高分辨率绘制后缩小，平滑网格和轨迹。","Render the scope graphics at 2x/4x resolution and downscale - smoother "
              "traces and graticule lines for a bit more GPU work.","高解像度で描いてから縮小します。","고해상도로 그린 후 축소합니다."));
        ImGui::SetNextItemWidth(160 * u);
        ImGui::SliderFloat(pvText("源图像模糊","Source blur","入力ぼかし","입력 흐림"), &g_set.sourceBlur, 0.0f, 8.0f, "%.1f px");
        UiReset(g_set.sourceBlur, UiDefaults().sourceBlur);
        UiTip(pvText("在分析前抑制源图像中的抖动噪声。单位为像素。","Gaussian-blur the capture before it reaches the scopes, so dither and "
              "single-pixel noise stop registering and the traces show the underlying "
              "levels. Radius in source pixels.","解析前にディザノイズを抑えます。単位は画素です。","분석 전에 노이즈를 줄입니다. 단위는 픽셀입니다."));
        if (g_set.sourceBlur > 0.05f) {
            ImGui::Checkbox(pvText("模糊影响波形包络","Blur affects waveform extents","包絡線もぼかす","파형 외곽에도 흐림 적용"), &g_set.blurExtents);
            UiReset(g_set.blurExtents, UiDefaults().blurExtents);
            UiTip(pvText("关闭时包络保留未模糊的真实峰值。","Feed the blurred image to the waveform extents trace too. Off = "
                  "extents keep reading the sharp source, so true single-pixel peaks "
                  "stay visible while the main trace is smoothed.","オフでは元のピーク値を保持します。","끄면 원본 피크를 유지합니다."));
        }
        ImGui::Checkbox(pvText("显示刷新率","Show FPS","FPS を表示","FPS 표시"), &g_set.showFps);
        UiReset(g_set.showFps, UiDefaults().showFps);
        ImGui::Checkbox(pvText("悬停取样标记","Hover probe markers","プローブマーカー","커서 샘플 표시"), &g_set.showHoverProbe);
        UiReset(g_set.showHoverProbe, UiDefaults().showHoverProbe);
        UiTip(pvText("在各图中标出指针处的亮度与 RGB。","Mark where the pixel under your mouse lands on each scope: a white "
              "circle for luminance and R/G/B circles for the channels. Works while "
              "hovering over the video.","カーソル位置の輝度と RGB を表示します。","각 그래프에 커서 위치의 휘도와 RGB를 표시합니다."));
        ImGui::SameLine(); ImGui::SetNextItemWidth(70 * u);
        ImGui::SliderFloat(pvText("标记大小","Size","マーカーサイズ","표식 크기"), &g_set.hoverCircleRadius, 3.0f, 24.0f, "%.0f");
        UiReset(g_set.hoverCircleRadius, UiDefaults().hoverCircleRadius);
        ImGui::Checkbox(pvText("顶部取样与峰值","Hover/peak readout (top)","上部に測定値を表示","상단 샘플 및 피크"), &g_set.showHoverReadout);
        UiReset(g_set.showHoverReadout, UiDefaults().showHoverReadout);
        UiTip(pvText("悬停时显示像素亮度，否则显示整帧峰值。","The numbers top-center: the hovered pixel's luminance and R/G/B in "
              "nits, or the frame's peak values when nothing is hovered.","カーソル位置の値またはフレームのピークを表示します。","커서 샘플 또는 프레임 피크를 표시합니다."));
        ImGui::SameLine(); ImGui::Checkbox(pvText("8 位 SDR","8-bit SDR","8 ビット SDR","8비트 SDR"), &g_set.showSdr8bit);
        UiReset(g_set.showSdr8bit, UiDefaults().showSdr8bit);
        UiTip(pvText("相对 SDR 白点读取 0–255 码值。","Also show the readout values as 8-bit SDR code levels (0-255) relative "
              "to the current SDR white; anything brighter reads 255+.","SDR 白を基準に 0–255 で表示します。","SDR 화이트 기준 0–255 값입니다."));
        if (g_set.showHoverReadout) {
            ImGui::Checkbox(pvText("读数背景","Readout background","数値の背景","수치 배경"), &g_set.readoutBg);
            UiReset(g_set.readoutBg, UiDefaults().readoutBg);
            UiTip(pvText("给顶部读数添加深色背景。","Draw a translucent dark box behind the top readout so it stays "
                  "legible over bright scope content.","数値の背面を暗くします。","상단 수치에 어두운 배경을 추가합니다."));
            ImGui::SameLine(); ImGui::Checkbox(pvText("平均亮度","Average luminance","平均輝度","평균 휘도"), &g_set.showAvgLuminance);
            UiReset(g_set.showAvgLuminance, UiDefaults().showAvgLuminance);
            UiTip(pvText("计算监看区域的 Rec.709 平均亮度。","Also show the average luminance of the scoped region: the mean "
                  "Rec.709 luminance of every pixel, in nits - the frame's overall "
                  "light level (SKIV calls this Avg Luminance).","範囲内の Rec.709 平均輝度を計算します。","영역의 Rec.709 평균 휘도를 계산합니다."));
        }
        ImGui::Checkbox(pvText("光标处亮度值","Nit value at cursor","カーソルの輝度","커서 위치 휘도"), &g_set.showCursorNits);
        UiReset(g_set.showCursorNits, UiDefaults().showCursorNits);
        UiTip(pvText("在波形或直方图旁显示光标处的轴值。","Attach a small nit label to the mouse cursor while hovering the "
              "waveform or histogram, reading the axis value at that position.","波形やヒストグラムの軸の値を示します。","파형 또는 히스토그램 축 값을 표시합니다."));
    }

    if (ImGui::CollapsingHeader(pvText("坐标网格","Graticule","目盛り","눈금"), ImGuiTreeNodeFlags_DefaultOpen)) {
        ImGui::Checkbox(pvText("BT.1886 输出用 10 位刻度","10-bit scale for BT.1886","BT.1886 出力に10bit目盛","BT.1886 출력 10비트 눈금"), &g_set.autoCode);
        UiReset(g_set.autoCode,UiDefaults().autoCode);
        // (no right-click reset on the swatch: ColorEdit owns that gesture)
        ImGui::ColorEdit3(pvText("颜色","Color","色","색상"), &g_set.graticuleColor.x, ImGuiColorEditFlags_NoInputs);
        UiTip(pvText("调节轴线、刻度和标签。","The graticule is the measurement scale drawn over the scopes - axis "
              "lines, ticks and labels.","軸、目盛り、ラベルを調整します。","축과 눈금, 레이블을 조절합니다."));
        ImGui::SliderFloat(pvText("不透明度","Opacity","不透明度","불투명도"), &g_set.graticuleOpacity, 0.0f, 1.0f);
        UiReset(g_set.graticuleOpacity, UiDefaults().graticuleOpacity);
    }

    if (ImGui::CollapsingHeader(pvText("布局","Layout","レイアウト","레이아웃"), ImGuiTreeNodeFlags_DefaultOpen)) {
        ImGui::Checkbox(pvText("垂直排列面板","Stack panels vertically","パネルを縦に配置","패널 세로 배치"), &g_set.layoutStacked);
        UiReset(g_set.layoutStacked, UiDefaults().layoutStacked);
        UiTip(pvText("上下排列多面板，右键单击 2 或 4 也能切换。","Arrange multi-panel layouts top-to-bottom instead of left-to-right - "
              "for a portrait monitor or a tall, narrow window. 2 panels stack; the "
              "4-panel grid keeps panel 2 under panel 1. Right-clicking the 2 / 4 "
              "buttons top-right flips this too.","縦に並べます。2 または 4 の右クリックでも変更できます。","세로로 배치합니다. 2 또는 4를 우클릭해도 됩니다."));
    }

    int count = (int)g_set.layout;
    for (int i = 0; i < count; ++i) {
        ImGui::PushID(1000 + i);
        char hdr[64]; snprintf(hdr, sizeof(hdr), pvText("面板 %d · %s","Panel %d - %s","パネル %d · %s","패널 %d · %s"), i + 1, ScopeTypeName(g_set.panelScope[i]));
        if (ImGui::CollapsingHeader(hdr, ImGuiTreeNodeFlags_DefaultOpen)) {
            ImGui::SetNextItemWidth(180 * u);
            ScopeCombo(pvText("示波器","Scope","スコープ","스코프"), g_set.panelScope[i]);
            if (g_panels[i].Scope()) g_panels[i].Scope()->DrawControls(g_set);
        }
        ImGui::PopID();
    }

    if (ImGui::CollapsingHeader(pvText("偏好设置","Preferences","環境設定","환경 설정"))) {
        ImGui::Checkbox(pvText("显示操作提示","Show tooltips","ヒントを表示","도움말 표시"), &g_set.showTooltips);
        UiReset(g_set.showTooltips, UiDefaults().showTooltips);
    }
    ImGui::PopStyleColor(3);
    ImGui::End();
}
// For the SDR code axis invert the same display EOTF as video.hlsl.
static void Sdr8(float scrgb, float sdrNorm, bool displayCode, char* out, size_t n) {
    float v = scrgb / (sdrNorm > 1e-4f ? sdrNorm : 1.0f);
    if (v > 1.0f) { snprintf(out, n, "255+"); return; }
    if (v < 0.0f) v = 0.0f;
    float e = displayCode ? powf(v, 1.0f / 2.4f) : (v <= 0.0031308f) ? 12.92f * v : 1.055f * powf(v, 1.0f / 2.4f) - 0.055f;
    snprintf(out, n, "%d", (int)(e * 255.0f + 0.5f));
}

// L/R/G/B nit readout (+ optional 8-bit SDR) top-center. Shows the hovered
// pixel when the cursor is over the target region; otherwise falls back to the
// per-channel PEAKS of the region (four independent maxima — the brightest
// pixel in luminance is not necessarily the brightest in any one channel).
// The optional average luminance is a region statistic, so it trails the first
// line in both modes.
static void DrawHoverReadout(const ScopeFrame& probe, const Settings& s, float sdrNits,
                             const float peakLRGB[4], float avgLum, bool peaksValid,
                             ImVec2 a0, ImVec2 a1, float avoidLeftX, float avoidRightX) {
    if (!s.showHoverReadout) return;
    const bool peaks = !probe.probeValid;
    if (peaks && !peaksValid) return;

    float rgb[3]; double lum;
    if (peaks) {
        lum = peakLRGB[0];
        rgb[0] = peakLRGB[1]; rgb[1] = peakLRGB[2]; rgb[2] = peakLRGB[3];
    } else {
        lum = 0.2126390 * probe.probeRGB[0] + 0.7151686 * probe.probeRGB[1] + 0.0721923 * probe.probeRGB[2];
        rgb[0] = probe.probeRGB[0]; rgb[1] = probe.probeRGB[1]; rgb[2] = probe.probeRGB[2];
    }
    char vl[32], vr[32], vg[32], vb[32];
    FormatNits(std::max(0.0, lum) * 80.0,     vl, sizeof(vl));
    FormatNits(std::max(0.0f, rgb[0]) * 80.0, vr, sizeof(vr));
    FormatNits(std::max(0.0f, rgb[1]) * 80.0, vg, sizeof(vg));
    FormatNits(std::max(0.0f, rgb[2]) * 80.0, vb, sizeof(vb));

    // Channel letters get channel colors (blue brightened so it reads on black).
    const ImU32 white = IM_COL32(235, 235, 235, 240);
    const ImU32 dim   = IM_COL32(180, 200, 235, 230);
    const ImU32 colR  = IM_COL32(255,  40,  40, 240);
    const ImU32 colG  = IM_COL32( 40, 220,  40, 240);
    const ImU32 colB  = IM_COL32(  0, 123, 255, 240);

    struct Seg { char txt[40]; ImU32 col; };
    Seg segs[16]; int nseg = 0;
    auto add = [&](const char* t, ImU32 c) {
        snprintf(segs[nseg].txt, sizeof(segs[nseg].txt), "%s", t); segs[nseg].col = c; ++nseg;
    };
    add("L ", white); add(vl, white); add("    ", white);
    add("R ", colR);  add(vr, white); add("   ", white);
    add("G ", colG);  add(vg, white); add("   ", white);
    add("B ", colB);  add(vb, white); add(peaks ? pvText("   峰值 尼特","   peak nits","   ピーク nit","   피크 니트") : pvText("   尼特","   nits","   nit","   니트"), white);
    if (s.showAvgLuminance && peaksValid) {
        char va[32];
        FormatNits(std::max(0.0f, avgLum) * 80.0, va, sizeof(va));
        add(pvText("     均值 ","     avg ","     平均 ","     평균 "), dim); add(va, white);
    }

    float widths[16]; float total = 0;
    for (int i = 0; i < nseg; ++i) { widths[i] = ImGui::CalcTextSize(segs[i].txt).x; total += widths[i]; }

    char line2[160] = "";
    if (s.showSdr8bit) {
        float sn = sdrNits / 80.0f;
        char r[8], g[8], b[8];
        Sdr8(rgb[0], sn, s.displayCode, r, sizeof(r)); Sdr8(rgb[1], sn, s.displayCode, g, sizeof(g)); Sdr8(rgb[2], sn, s.displayCode, b, sizeof(b));
        snprintf(line2, sizeof(line2), "SDR  %s, %s, %s", r, g, b);
    }

    ImDrawList* dl = ImGui::GetWindowDrawList();
    float cx = (a0.x + a1.x) * 0.5f;
    const float lineH = ImGui::GetTextLineHeight();
    const float su = UiScale();
    // PvPlayer compact mode uses the space before the toolbar. Keep the
    // readout off the curve and the CIE labels even at 550 logical pixels.
    if (s.layout!=LayoutMode::Single && ImGui::GetIO().DisplaySize.x<850*su) {
        const float limit=avoidLeftX-8*su;
        if(limit>=234*su) {
            const char* labels[]={"L","R","G","B"};
            const char* numbers[]={vl,vr,vg,vb};
            ImU32 colors[]={white,colR,colG,colB};
            float x=8*su;
            for(int i=0;i<4;i++) {
                dl->AddText(ImVec2(x,2*su),colors[i],labels[i]);
                dl->AddText(ImVec2(x+11*su,2*su),white,numbers[i]);
                x+=(limit-8*su)*.25f;
            }
            char tail[128];
            snprintf(tail,sizeof(tail),"%s    %s",peaks?pvText("峰值 尼特","Peak nits","ピーク nit","피크 니트"):pvText("尼特","Nits","nit","니트"),line2);
            if(s.showAvgLuminance && peaksValid && limit>310*su)
                snprintf(tail+strlen(tail),sizeof(tail)-strlen(tail),pvText("  均值 %.2f","  Avg %.2f","  平均 %.2f","  평균 %.2f"),avgLum*80);
            dl->AddText(ImVec2(8*su,16*su),dim,tail);
        } else if(limit>80*su) {
            char text[64]; snprintf(text,sizeof(text),"L %s nit",vl);
            dl->AddText(ImVec2(6*su,7*su),white,text);
        }
        return;
    }
    const float bw = std::max(total, line2[0] ? ImGui::CalcTextSize(line2).x : 0.0f);
    if (bw > ImGui::GetIO().DisplaySize.x - 8*su) return;
    cx=std::clamp(cx, bw*0.5f+4*su,ImGui::GetIO().DisplaySize.x-bw*0.5f-4*su);
    float y = a0.y + 11 * su;  // moved 5px down so it clears the 10k line
    // If the readout would run under the top-right button strip or (multi-panel
    // layouts) the readout panel's top-left scope combo, drop it a row instead
    // of colliding.
    if ((avoidLeftX  > 0.0f && cx + bw * 0.5f + 8 * su > avoidLeftX) ||
        (avoidRightX > 0.0f && cx - bw * 0.5f - 8 * su < avoidRightX))
        y += ImGui::GetFrameHeight() + 6 * su;
    float w2 = line2[0] ? ImGui::CalcTextSize(line2).x : 0.0f;

    // Optional translucent black plate behind the readout for legibility.
    if (s.readoutBg) {
        float bh = lineH + (line2[0] ? lineH + 2 * su : 0);
        ImVec2 p0(cx - bw * 0.5f - 6 * su, y - 3 * su);
        ImVec2 p1(cx + bw * 0.5f + 6 * su, y + bh + 3 * su);
        dl->AddRectFilled(p0, p1, IM_COL32(0, 0, 0, 140), 4.0f * su);
    }

    float x = cx - total * 0.5f;
    for (int i = 0; i < nseg; ++i) { dl->AddText(ImVec2(x, y), segs[i].col, segs[i].txt); x += widths[i]; }
    if (line2[0])
        dl->AddText(ImVec2(cx - w2 * 0.5f, y + lineH + 2 * su), dim, line2);
}

// Quad-cell width that panel i's fixed-aspect scope (vectorscope/CIE) can
// actually use at the given cell height — its graph plus label margins. 0 for
// stretchy scopes that take whatever width they get (and if the scope failed
// to create, which keeps the split centered).
static float IdealCellW(int i, float cellH, const Settings& s) {
    IScope* sc = g_panels[i].Scope();
    float aspect = sc ? sc->AspectRatio() : 0.0f;
    if (aspect <= 0.0f) return 0.0f;
    Margins m = sc->GetMargins(s);
    const float u = UiScale();
    return (cellH - (m.t + m.b) * u) * aspect + (m.l + m.r) * u;
}

// Transpose of IdealCellW for the stacked quad: the cell height panel i's
// fixed-aspect scope can use at the given cell width.
static float IdealCellH(int i, float cellW, const Settings& s) {
    IScope* sc = g_panels[i].Scope();
    float aspect = sc ? sc->AspectRatio() : 0.0f;
    if (aspect <= 0.0f) return 0.0f;
    Margins m = sc->GetMargins(s);
    const float u = UiScale();
    return (cellW - (m.l + m.r) * u) / aspect + (m.t + m.b) * u;
}

// Layout rects within the given content area. stacked transposes the
// multi-panel layouts for portrait monitors: 2-up becomes top/bottom, and the
// quad goes column-major (panel 2 under panel 1, panels 3/4 in the right
// column — 1-based as in the UI; indices 0..3 elsewhere). split: absolute x
// (y when stacked) of the quad's movable divider (<0 = centered).
static void LayoutRects(ImVec2 p0, ImVec2 p1, int count, bool stacked, float split, ImVec2 out0[4], ImVec2 out1[4]) {
    if (count == 1) { out0[0] = p0; out1[0] = p1; return; }
    // Lay out with the divider on the x axis; for the stacked layouts that's
    // the transposed area, so swap x/y on the way in and back out.
    auto T = [stacked](ImVec2 v) { return stacked ? ImVec2(v.y, v.x) : v; };
    ImVec2 a0 = T(p0), a1 = T(p1);
    float w = a1.x - a0.x, h = a1.y - a0.y;
    const float pad = 2.0f;
    if (count == 2) {
        out0[0] = a0;                                   out1[0] = ImVec2((split>0 ? split:a0.x+w*.5f) - pad, a1.y);
        out0[1] = ImVec2((split>0 ? split:a0.x+w*.5f) + pad, a0.y);  out1[1] = a1;
    } else {
        float mx = (split > 0.0f) ? split : a0.x + w * 0.5f, my = a0.y + h * 0.5f;
        out0[0] = a0;                          out1[0] = ImVec2(mx - pad, my - pad);
        out0[1] = ImVec2(mx + pad, a0.y);      out1[1] = ImVec2(a1.x, my - pad);
        out0[2] = ImVec2(a0.x, my + pad);      out1[2] = ImVec2(mx - pad, a1.y);
        out0[3] = ImVec2(mx + pad, my + pad);  out1[3] = a1;
    }
    for (int i = 0; i < count; ++i) { out0[i] = T(out0[i]); out1[i] = T(out1[i]); }
}
