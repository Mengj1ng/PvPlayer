// PvPlayer display measurement. Operates only on its own test process.
// Captures small sample strips INSIDE its visible image. No desktop images saved.
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <dxgi1_2.h>
#include <map>
#include <mmsystem.h>
#include <pdh.h>
#include <stdexcept>
#include <string>
#include <thread>
#include <vector>
#include <windows.h>
#include <wrl/client.h>
using Microsoft::WRL::ComPtr;
using namespace std;
constexpr int W = 32, H = 18;
using Tile = array<unsigned char, W * H>;
static double ms(LARGE_INTEGER x)
{
    static double freq = []() {
        LARGE_INTEGER f;
        QueryPerformanceFrequency(&f);
        return f.QuadPart / 1000.;
    }();
    return x.QuadPart / freq;
}
static double now()
{
    LARGE_INTEGER t;
    QueryPerformanceCounter(&t);
    return ms(t);
}
static void check(HRESULT hr)
{
    if (FAILED(hr))
        throw runtime_error("Direct3D failed " + to_string((unsigned)hr));
}
static void ensure(bool v, const char *what)
{
    if (!v)
        throw runtime_error(what);
}
struct Device
{
    ComPtr<ID3D11Device> dev;
    ComPtr<ID3D11DeviceContext> ctx;
    Device()
    {
        check(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0, D3D11_SDK_VERSION, &dev,
                                nullptr, &ctx));
    }
};
// A bounded D3D workload on a separate context. Keep only one dispatch in
// flight. Duty cycle is a request, utilization is measured independently.
static void stress(stop_token stop, int duty, atomic<bool> &failed)
{
    try
    {
        Device g;
        const char shader[] = R"(
    RWTexture2D<float> outTex:register(u0);
    [numthreads(8,8,1)] void main(uint3 p:SV_DispatchThreadID){
      float4 a=float4(p.x,p.y,p.x-p.y,p.x+p.y)*.0001;
      [loop]for(int i=0;i<128;i++)a=frac(a.wxyz*a.zwxy+float4(.7152,.2951,.9661,.618)*a+.17);
      outTex[p.xy]=dot(a,a);
    })";
        ComPtr<ID3DBlob> code;
        check(
            D3DCompile(shader, sizeof(shader) - 1, nullptr, nullptr, nullptr, "main", "cs_5_0", 0, 0, &code, nullptr));
        ComPtr<ID3D11ComputeShader> cs;
        check(g.dev->CreateComputeShader(code->GetBufferPointer(), code->GetBufferSize(), nullptr, &cs));
        D3D11_TEXTURE2D_DESC d{};
        d.Width = 1536;
        d.Height = 1024;
        d.MipLevels = d.SampleDesc.Count = d.ArraySize = 1;
        d.Format = DXGI_FORMAT_R32_FLOAT;
        d.BindFlags = D3D11_BIND_UNORDERED_ACCESS;
        ComPtr<ID3D11Texture2D> tex;
        ComPtr<ID3D11UnorderedAccessView> target;
        check(g.dev->CreateTexture2D(&d, nullptr, &tex));
        check(g.dev->CreateUnorderedAccessView(tex.Get(), nullptr, &target));
        g.ctx->CSSetShader(cs.Get(), nullptr, 0);
        g.ctx->CSSetUnorderedAccessViews(0, 1, target.GetAddressOf(), nullptr);
        ComPtr<ID3D11Query> q;
        D3D11_QUERY_DESC qd{D3D11_QUERY_EVENT, 0};
        check(g.dev->CreateQuery(&qd, &q));
        auto limit = now() + 45000;
        double next = now();
        while (!stop.stop_requested() && now() < limit)
        {
            double begin = now();
            if (begin < next)
            {
                Sleep(1);
                continue;
            }
            do
            {
                g.ctx->Dispatch(192, 128, 1);
                g.ctx->End(q.Get());
                g.ctx->Flush();
                HRESULT hr;
                while ((hr = g.ctx->GetData(q.Get(), nullptr, 0, 0)) == S_FALSE)
                {
                    if (stop.stop_requested() || now() > limit)
                        return;
                    SwitchToThread();
                }
                check(hr);
            } while (!stop.stop_requested() && now() - begin < 2.5);
            next = max(next, begin - 1.) + (now() - begin) * 100. / duty;
        }
    }
    catch (...)
    {
        failed = true;
    }
}
struct Busy
{
    PDH_HQUERY query{};
    PDH_HCOUNTER counter{};
    Busy()
    {
        if (PdhOpenQueryW(nullptr, 0, &query) == 0 &&
            PdhAddEnglishCounterW(query, L"\\GPU Engine(*)\\Utilization Percentage", 0, &counter) == 0)
            PdhCollectQueryData(query);
    }
    double read()
    {
        if (!counter || PdhCollectQueryData(query) != 0)
            return -1;
        DWORD len = 0, n = 0;
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &len, &n, nullptr);
        vector<BYTE> buf(len);
        auto items = (PPDH_FMT_COUNTERVALUE_ITEM_W)buf.data();
        if (!len || PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &len, &n, items) != 0)
            return -1;
        // Aggregate within a single physical engine, never sum different engines.
        map<wstring, double> engines;
        double peak = 0;
        for (DWORD i = 0; i < n; i++)
        {
            wstring name(items[i].szName);
            auto pos = name.find(L"luid_");
            if (pos == wstring::npos || items[i].FmtValue.CStatus > 1)
                continue;
            auto type = name.find(L"_engtype_");
            if (type == wstring::npos)
                continue;
            if (name.find(L"3D", type) == wstring::npos && name.find(L"Compute", type) == wstring::npos)
                continue;
            auto &v = engines[name.substr(pos, type - pos)];
            v += items[i].FmtValue.doubleValue;
            peak = max(v, peak);
        }
        return engines.empty() ? -1 : min(100., peak);
    }
    ~Busy()
    {
        if (query)
            PdhCloseQuery(query);
    }
};
struct Seen
{
    double t, copy;
    UINT merged;
    Tile pixels;
};
struct Capture : Device
{
    ComPtr<IDXGIOutputDuplication> dupe;
    ComPtr<ID3D11Texture2D> strips;
    UINT x, y, w, h;
    Capture(RECT roi, HWND win)
    {
        ComPtr<IDXGIDevice> dx;
        ComPtr<IDXGIAdapter> adapter;
        check(dev.As(&dx));
        check(dx->GetAdapter(&adapter));
        for (UINT i = 0;; i++)
        {
            ComPtr<IDXGIOutput> output;
            check(adapter->EnumOutputs(i, &output));
            DXGI_OUTPUT_DESC d;
            check(output->GetDesc(&d));
            if (d.Monitor != MonitorFromWindow(win, MONITOR_DEFAULTTONULL))
                continue;
            auto r = d.DesktopCoordinates;
            ensure(roi.left >= r.left && roi.top >= r.top && roi.right <= r.right && roi.bottom <= r.bottom,
                   "Video must be on one monitor");
            x = roi.left - r.left;
            y = roi.top - r.top;
            w = roi.right - roi.left;
            h = roi.bottom - roi.top;
            ComPtr<IDXGIOutput1> out;
            check(output.As(&out));
            check(out->DuplicateOutput(dev.Get(), &dupe));
            break;
        }
        D3D11_TEXTURE2D_DESC d{};
        d.Width = w;
        d.Height = H * 4;
        d.MipLevels = d.SampleDesc.Count = d.ArraySize = 1;
        d.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
        d.Usage = D3D11_USAGE_STAGING;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        check(dev->CreateTexture2D(&d, nullptr, &strips));
    }
    void poll(vector<Seen> &samples)
    {
        DXGI_OUTDUPL_FRAME_INFO info{};
        ComPtr<IDXGIResource> res;
        auto hr = dupe->AcquireNextFrame(15, &info, &res);
        if (hr == DXGI_ERROR_WAIT_TIMEOUT)
            return;
        check(hr);
        if (!info.LastPresentTime.QuadPart)
        {
            dupe->ReleaseFrame();
            return;
        }
        ComPtr<ID3D11Texture2D> screen;
        check(res.As(&screen));
        for (UINT j = 0; j < H * 4; j++)
        {
            UINT yy = y + ((j * 2 + 1) * h / (H * 8));
            D3D11_BOX box{x, yy, 0, x + w, yy + 1, 1};
            ctx->CopySubresourceRegion(strips.Get(), 0, 0, j, 0, screen.Get(), 0, &box);
        }
        dupe->ReleaseFrame();
        D3D11_MAPPED_SUBRESOURCE m;
        check(ctx->Map(strips.Get(), 0, D3D11_MAP_READ, 0, &m));
        Seen s{ms(info.LastPresentTime), now(), info.AccumulatedFrames, {}};
        for (int j = 0; j < H; j++)
            for (int i = 0; i < W; i++)
            {
                unsigned sum = 0;
                for (int a = 0; a < 4; a++)
                {
                    auto line = (unsigned char *)m.pData + (j * 4 + a) * m.RowPitch;
                    for (int b = 0; b < 8; b++)
                    {
                        auto pixel = line + 4 * ((i * 16 + 2 * b + 1) * w / (W * 16));
                        sum += pixel[2] * 54 + pixel[1] * 183 + pixel[0] * 19;
                    }
                }
                s.pixels[j * W + i] = sum / 8192;
            }
        ctx->Unmap(strips.Get(), 0);
        samples.push_back(s);
    }
};
struct Point
{
    double t;
    int frame;
};
static DWORD pid;
static HWND win;
static BOOL CALLBACK findWin(HWND h, LPARAM)
{
    DWORD p = 0;
    GetWindowThreadProcessId(h, &p);
    wchar_t name[64] = {};
    if (p == pid && IsWindowVisible(h) && GetClassNameW(h, name, 64) && wstring(name) == L"PvPlayer.Main.1")
    {
        win = h;
        return FALSE;
    }
    return TRUE;
}
static bool owned(POINT pt)
{
    DWORD id = 0;
    GetWindowThreadProcessId(WindowFromPoint(pt), &id);
    return id == pid && IsWindowVisible(win) && !IsIconic(win);
}
static void button(bool down)
{
    INPUT i{};
    i.type = INPUT_MOUSE;
    i.mi.dwFlags = down ? MOUSEEVENTF_LEFTDOWN : MOUSEEVENTF_LEFTUP;
    ensure(SendInput(1, &i, sizeof(i)) == 1, "Cannot inject the timeline button");
}
struct Mouse
{
    POINT saved{};
    bool down = false;
    Mouse()
    {
        GetCursorPos(&saved);
    }
    ~Mouse()
    {
        if (down)
        {
            try
            {
                button(false);
            }
            catch (...)
            {
            }
        }
        SetCursorPos(saved.x, saved.y);
    }
};
static double delta(const Tile &a, const Tile &b)
{
    unsigned v = 0;
    for (int k = 2 * W; k < 16 * W; k++)
        v += abs(a[k] - b[k]);
    return v / (14. * W);
}
static double pct(vector<double> a, double p)
{
    if (a.empty())
        return -1;
    sort(a.begin(), a.end());
    return a[(size_t)((a.size() - 1) * p)];
}
int wmain(int argc, wchar_t **argv)
{
    try
    {
        ensure(argc == 7, "Usage: visible-drag PID ref.gray log.csv duty warmup_ms trace_ms");
        pid = wcstoul(argv[1], nullptr, 10);
        int duty = _wtoi(argv[4]), warm = _wtoi(argv[5]), duration = _wtoi(argv[6]);
        ensure(pid && duty >= 0 && duty <= 70 && warm >= 300 && warm <= 25000 && duration >= 2000 && duration <= 12000,
               "Bad arguments");
        bool playback = wstring(argv[2]) == L"markers";
        vector<Tile> reference;
        if (!playback)
        {
            FILE *fp = _wfopen(argv[2], L"rb");
            ensure(fp, "Missing reference");
            Tile tile;
            while (reference.size() < 100000 && fread(&tile, 1, sizeof(tile), fp) == sizeof(tile))
                reference.push_back(tile);
            fclose(fp);
            ensure(reference.size() > 120 && reference.size() < 100000, "Wrong frame count");
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        timeBeginPeriod(1);
        for (int n = 0; n < 160 && !win; n++)
        {
            EnumWindows(findWin, 0);
            Sleep(50);
        }
        ensure(win, "No visible PvPlayer window for test PID");
        int width = min({1536, GetSystemMetrics(SM_CXSCREEN) - 80,
                         (GetSystemMetrics(SM_CYSCREEN) - 60 - MulDiv(130, GetDpiForWindow(win), 96)) * 16 / 9});
        width -= width % 16;
        int height = width * 9 / 16 + MulDiv(130, GetDpiForWindow(win), 96);
        ensure(height < GetSystemMetrics(SM_CYSCREEN) - 50, "Insufficient display height");
        ShowWindow(win, SW_RESTORE);
        SetWindowPos(win, HWND_TOPMOST, (GetSystemMetrics(SM_CXSCREEN) - width) / 2, 30, width, height, SWP_SHOWWINDOW);
        SetForegroundWindow(win);
        atomic<bool> failed = false;
        jthread load;
        if (duty)
            load = jthread(stress, duty, ref(failed));
        Sleep(warm);
        RECT rc{};
        GetClientRect(win, &rc);
        double scale = GetDpiForWindow(win) / 96.;
        POINT org{};
        ClientToScreen(win, &org);
        int vx = org.x, vy = org.y + lround(46 * scale), vw = rc.right, vh = rc.bottom - lround(130 * scale);
        ensure(vw > 760 && vh > 400, "Test window too small");
        if (vw * 9 > vh * 16)
        {
            int w = vh * 16 / 9;
            vx += (vw - w) / 2;
            vw = w;
        }
        else
        {
            int h = vw * 9 / 16;
            vy += (vh - h) / 2;
            vh = h;
        }
        RECT roi{vx, vy, vx + vw, vy + vh};
        printf("pid=%lu client=%ldx%ld scale=%.3f video=%dx%d frames=%zu duty=%d\n", pid, rc.right, rc.bottom, scale,
               vw, vh, reference.size(), duty);
        int lx = lround(rc.right / scale);
        auto pos = [&](double progress) {
            double fraction = progress < .5 ? .14 + .78 * progress : .53 - .68 * (progress - .5);
            int x = lround(16 + fraction * (lx - 32));
            return POINT{org.x + lround(x * scale), org.y + rc.bottom - lround(63 * scale)};
        };
        ensure(owned(pos(0)) && owned(pos(.5)) && owned({vx + vw / 2, vy + vh / 2}), "Test region obscured");
        Capture sensor(roi, win);
        vector<Seen> frames;
        frames.reserve(5000);
        vector<Point> sent;
        vector<double> gpu;
        Busy busy;
        double start = 0, release = 0;
        for (int i = 0; i < 8; i++)
            sensor.poll(frames);
        frames.clear();
        if (playback)
        {
            double start = now(), tick = start, last = 0;
            int first = -1, prev = -1, count = 0, unknown = 0, backwards = 0, merged = 0;
            while (now() - start < duration)
            {
                ensure(!failed && owned({vx + vw / 2, vy + vh / 2}) && GetAsyncKeyState(VK_ESCAPE) >= 0,
                       "Playback interrupted");
                sensor.poll(frames);
                if (now() - tick > 700)
                {
                    gpu.push_back(busy.read());
                    tick = now();
                }
            }
            load.request_stop();
            FILE *out = _wfopen(argv[3], L"wb");
            ensure(out, "Output unavailable");
            fprintf(out, "desktop_ms,frame,merged\n");
            vector<double> gaps;
            for (auto &f : frames)
            {
                if (f.t < start)
                    continue;
                int mark = 0;
                bool valid = true;
                for (int i = 0; i < 16; i++)
                {
                    int a = f.pixels[9 * W + 2 * i], b = f.pixels[9 * W + 2 * i + 1];
                    valid &= (a < 60 && b < 60) || (a > 190 && b > 190);
                    if (a > 190)
                        mark |= 1 << i;
                }
                int n = valid && (mark & 3) == 1 ? mark >> 2 : -1;
                fprintf(out, "%.3f,%d,%u\n", f.t - start, n, f.merged);
                if (f.merged > 1)
                    merged += f.merged - 1;
                if (n < 0)
                {
                    unknown++;
                    continue;
                }
                if (n == prev)
                    continue;
                if (first < 0)
                    first = n;
                if (n < prev)
                    backwards++;
                if (last > 0)
                    gaps.push_back(f.t - last);
                last = f.t;
                prev = n;
                count++;
            }
            fclose(out);
            double elapsed = 0;
            for (auto g : gaps)
                elapsed += g;
            ensure(count > 3 && !backwards && !unknown && elapsed >= duration * .9,
                   "Invalid frame markers or playback stopped");
            printf("playback changed=%d first=%d last=%d skipped=%d unknown=%d display_hz=%.2f gap_ms_p95=%.2f "
                   "gap_max=%.2f merge=%d GPU3D_p50=%.1f GPU3D_p95=%.1f\n",
                   count, first, prev, prev - first + 1 - count, unknown, 1000. * (count - 1) / elapsed, pct(gaps, .95),
                   pct(gaps, 1), merged, pct(gpu, .5), pct(gpu, .95));
            return 0;
        }

        {
            Mouse mouse;
            POINT first = pos(0);
            ensure(SetCursorPos(first.x, first.y), "No interactive desktop");
            Sleep(30);
            ensure(owned(first), "Not the player's timeline");
            start = now();
            ensure(GetAsyncKeyState(VK_LBUTTON) >= 0 && GetForegroundWindow() == win, "Not ready for input");
            button(true);
            mouse.down = true;
            atomic<bool> quit = false;
            jthread sender([&](stop_token st) {
                auto last = -1L;
                while (!st.stop_requested())
                {
                    double t = now();
                    if (t - start >= duration)
                        return;
                    auto pt = pos((t - start) / duration);
                    if (pt.x != last)
                    {
                        if (GetForegroundWindow() != win || !owned(pt) || GetAsyncKeyState(VK_ESCAPE) < 0 ||
                            !SetCursorPos(pt.x, pt.y))
                        {
                            quit = true;
                            return;
                        }
                        auto p = lround((pt.x - org.x) / scale);
                        sent.push_back({t, int(round((p - 16.) / (lx - 32) * reference.size()))});
                        last = pt.x;
                    }
                    Sleep(2);
                }
            });
            double tick = start;
            while (now() - start < duration && !quit)
            {
                sensor.poll(frames);
                if (now() - tick > 700)
                {
                    gpu.push_back(busy.read());
                    tick = now();
                }
            }
            sender.request_stop();
            sender.join();
            release = now();
            button(false);
            mouse.down = false;
            ensure(!quit && !failed, "Stopped on lost focus, Escape or load error");
            while (now() - release < 650)
                sensor.poll(frames);
        }
        load.request_stop();
        SetWindowPos(win, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE);
        ensure(!frames.empty() && sent.size() > 20, "No live desktop updates");
        FILE *out = _wfopen(argv[3], L"wb");
        ensure(out, "Output unavailable");
        fprintf(out, "desktop_ms,copy_ms,merged,change_mad,target,match,mae,separation,input_age_ms,accepted\n");
        vector<double> gaps, ages, cost;
        int changed = 0, held = 0;
        double prev = start, landed = -1;
        Tile last = frames.front().pixels;
        for (const auto &f : frames)
        {
            if (f.t < start)
                continue;
            auto end = upper_bound(sent.begin(), sent.end(), f.t, [](double t, const Point &p) { return t < p.t; });
            if (end == sent.begin())
                continue;
            double diff = delta(f.pixels, last);
            double best = 999, second = 999, age = -1;
            int match = -1;
            for (auto p = end; p != sent.begin();)
            {
                --p;
                if (f.t - p->t > 850)
                    break;
                double err = delta(f.pixels, reference.at(p->frame));
                if (err < best)
                {
                    best = err;
                    match = p->frame;
                    age = f.t - p->t;
                }
            }
            // Measure ambiguity against the final match, independent of scan order.
            for (auto p = end; p != sent.begin();)
            {
                --p;
                if (f.t - p->t > 850)
                    break;
                if (abs(match - p->frame) > 2)
                    second = min(second, delta(f.pixels, reference.at(p->frame)));
            }
            int target = (end - 1)->frame;
            bool valid = best < 12 && second - best > .35 && second < 999;
            bool counted = false;
            if (f.t <= release)
            {
                cost.push_back(f.copy - f.t);
                if (diff >= .65)
                {
                    last = f.pixels;
                    changed++;
                    gaps.push_back(f.t - prev);
                    prev = f.t;
                    if (valid)
                    {
                        counted = true;
                        ages.push_back(age);
                    }
                }
                if (f.merged > 1)
                    held += f.merged - 1;
            }
            else if (landed < 0 && delta(f.pixels, reference.at(sent.back().frame)) < 6)
                landed = f.t - release;
            fprintf(out, "%.3f,%.3f,%u,%.2f,%d,%d,%.2f,%.2f,%.3f,%d\n", f.t - start, f.copy - f.t, f.merged, diff,
                    target, match, best, second - best, age, counted ? 1 : 0);
        }
        fclose(out);
        gaps.push_back(release - prev);
        printf("visible inputs=%zu samples=%zu changed=%d matched=%zu seconds=%.3f display_hz=%.2f input_ms_p50=%.2f "
               "input_ms_p95=%.2f gap_ms_p95=%.2f gap_max=%.2f merge=%d copy_p95=%.2f release_near_ms=%.2f "
               "GPU3D_p50=%.1f GPU3D_p95=%.1f\n",
               sent.size(), cost.size(), changed, ages.size(), (release - start) / 1000.,
               changed * 1000. / (release - start), pct(ages, .5), pct(ages, .95), pct(gaps, .95), pct(gaps, 1), held,
               pct(cost, .95), landed, pct(gpu, .5), pct(gpu, .95));
        ensure(changed > 3, "No matching visible motion");
        return 0;
    }
    catch (const exception &e)
    {
        fprintf(stderr, "Visible trial invalid: %s\n", e.what());
        return 1;
    }
}
