// SPDX-License-Identifier: GPL-3.0-only
// Run the production compute shaders on an isolated D3D11 device.
// No window, capture, screen colour profile or mpv involved in this test.
#include "scope/ChromaMath.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <map>
#include <stdexcept>
#include <string>
#include <vector>
#include <windows.h>
#include <wrl/client.h>
using Microsoft::WRL::ComPtr;
using namespace std;
using RGBf = array<double, 3>;

static void check(HRESULT hr)
{
    if (FAILED(hr))
        throw runtime_error("D3D HRESULT " + to_string((unsigned)hr));
}
static UINT bits(float x)
{
    UINT u;
    memcpy(&u, &x, 4);
    return u;
}
static double half_value(uint16_t h)
{
    int exponent = (h >> 10) & 31;
    if (exponent == 31)
        throw runtime_error("Non-finite FP16 sample");
    return (h & 32768 ? -1 : 1) * ldexp((h & 1023) + (exponent ? 1024 : 0), max(exponent, 1) - 25);
}
struct Texture
{
    ComPtr<ID3D11Texture2D> tex;
    ComPtr<ID3D11ShaderResourceView> srv;
    ComPtr<ID3D11UnorderedAccessView> uav;
};
struct Lab
{
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> ctx;
    map<wstring, ComPtr<ID3D11ComputeShader>> programs;
    explicit Lab(bool warp)
    {
        check(D3D11CreateDevice(nullptr, warp ? D3D_DRIVER_TYPE_WARP : D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
                                D3D11_SDK_VERSION, &device, nullptr, &ctx));
    }
    Texture texture(UINT w, UINT h, DXGI_FORMAT fmt = DXGI_FORMAT_R32_UINT, const void *source = nullptr)
    {
        Texture t;
        D3D11_TEXTURE2D_DESC d{};
        d.Width = w;
        d.Height = h;
        d.Format = fmt;
        d.ArraySize = d.MipLevels = d.SampleDesc.Count = 1;
        d.BindFlags = D3D11_BIND_SHADER_RESOURCE | (source ? 0 : D3D11_BIND_UNORDERED_ACCESS);
        check(device->CreateTexture2D(&d, nullptr, &t.tex));
        check(device->CreateShaderResourceView(t.tex.Get(), nullptr, &t.srv));
        if (source)
            ctx->UpdateSubresource(t.tex.Get(), 0, nullptr, source, w * 8, 0);
        else
            check(device->CreateUnorderedAccessView(t.tex.Get(), nullptr, &t.uav));
        return t;
    }
    void run(const wchar_t *file, const char *entry, const Texture &src, vector<UINT> params, UINT width,
             vector<ID3D11UnorderedAccessView *> outputs)
    {
        auto &program = programs[file];
        if (!program)
        {
            ComPtr<ID3DBlob> code, err;
            HRESULT hr = D3DCompileFromFile(file, nullptr, D3D_COMPILE_STANDARD_FILE_INCLUDE, entry, "cs_5_0",
                                            D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &code, &err);
            if (FAILED(hr) && err)
                fprintf(stderr, "%s\n", (const char *)err->GetBufferPointer());
            check(hr);
            check(device->CreateComputeShader(code->GetBufferPointer(), code->GetBufferSize(), nullptr, &program));
        }
        D3D11_BUFFER_DESC desc{};
        desc.ByteWidth = (UINT)params.size() * 4;
        desc.BindFlags = D3D11_BIND_CONSTANT_BUFFER;
        D3D11_SUBRESOURCE_DATA init{params.data(), 0, 0};
        ComPtr<ID3D11Buffer> cb;
        check(device->CreateBuffer(&desc, &init, &cb));
        ctx->CSSetConstantBuffers(0, 1, cb.GetAddressOf());
        ctx->CSSetShader(program.Get(), nullptr, 0);
        ID3D11ShaderResourceView *input[] = {src.srv.Get(), src.srv.Get()};
        ctx->CSSetShaderResources(0, 2, input);
        UINT clear[4] = {};
        for (auto u : outputs)
            ctx->ClearUnorderedAccessViewUint(u, clear);
        ctx->CSSetUnorderedAccessViews(0, (UINT)outputs.size(), outputs.data(), nullptr);
        ctx->Dispatch((width + 7) / 8, 1, 1);
        ctx->ClearState();
    }
    template <class T> vector<T> read(const Texture &t)
    {
        D3D11_TEXTURE2D_DESC d;
        t.tex->GetDesc(&d);
        d.BindFlags = 0;
        d.Usage = D3D11_USAGE_STAGING;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        ComPtr<ID3D11Texture2D> staging;
        check(device->CreateTexture2D(&d, nullptr, &staging));
        ctx->CopyResource(staging.Get(), t.tex.Get());
        D3D11_MAPPED_SUBRESOURCE m;
        check(ctx->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &m));
        vector<T> out(d.Width * d.Height);
        for (UINT y = 0; y < d.Height; y++)
            memcpy(out.data() + d.Width * y, (char *)m.pData + y * m.RowPitch, d.Width * sizeof(T));
        ctx->Unmap(staging.Get(), 0);
        return out;
    }
    Texture rgb(const vector<RGBf> &samples)
    {
        vector<uint16_t> raw;
        for (auto rgb : samples)
        {
            for (auto v : rgb)
                raw.push_back((uint16_t)round(v * 65535.));
            raw.push_back(65535);
        }
        return texture((UINT)samples.size(), 1, DXGI_FORMAT_R16G16B16A16_UNORM, raw.data());
    }
    Texture decode(const Texture &t, UINT w, UINT transfer, UINT wide)
    {
        auto dst = texture(w, 1, DXGI_FORMAT_R16G16B16A16_FLOAT);
        run(L"../../video.hlsl", "main", t, {transfer, wide, w, 1}, w, {dst.uav.Get()});
        return dst;
    }
    vector<UINT> waveform(const Texture &t, UINT w, UINT rgb, UINT code)
    {
        UINT bins = code ? 1024 : 1080;
        auto dst = texture(w, bins * (rgb ? 3 : 1)), ext = texture(w, 6), col = texture(w, bins * 3);
        run(L"waveform_cs.hlsl", "CSHistogram", t,
            {w, bins, rgb ? 3u : 1u, rgb, w, w, 1, 0, 0, 0, w, 1, w, 1, 0, 1, code, 0, 0, 0}, w,
            {dst.uav.Get(), ext.uav.Get(), col.uav.Get()});
        return read<UINT>(dst);
    }
    vector<UINT> histogram(const Texture &t, UINT w, UINT code)
    {
        auto dst = texture(1024, 4);
        run(L"histogram_cs.hlsl", "CSHistogram", t, {1024, w, 1, 0, 0, 0, w, 1, w, 1, code, 0}, w, {dst.uav.Get()});
        return read<UINT>(dst);
    }
    array<double, 2> chroma(const Texture &t, UINT mode, UINT encoding, float scale = 1.f, bool outside = false)
    {
        auto dst = texture(1024, 1024);
        run(L"chroma_cs.hlsl", "CSMain", t, {1024,        mode,
                                             1,           1,
                                             0,           encoding,
                                             0,           0,
                                             0,           0,
                                             1,           1,
                                             1,           1,
                                             0,           0,
                                             0,           bits(mode == 1 ? .75f : .62f),
                                             0,           bits(mode == 1 ? .85f : .60f),
                                             bits(scale), bits(1.25f),
                                             0,           0},
            1, {dst.uav.Get()});
        const auto bins = read<UINT>(dst);
        auto it = find(bins.begin(), bins.end(), 1u);
        if (outside)
            return {it == bins.end() ? 0. : 1., 0.};
        if (it == bins.end())
            throw runtime_error("No chroma bin hit, mode=" + to_string(mode));
        auto i = distance(bins.begin(), it);
        return {(i % 1024 + .5) / 1024., (i / 1024 + .5) / 1024.};
    }
    array<double, 5> peak(const Texture &t, UINT w)
    {
        D3D11_BUFFER_DESC d{};
        d.ByteWidth = 32;
        d.BindFlags = D3D11_BIND_UNORDERED_ACCESS;
        d.MiscFlags = D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS;
        ComPtr<ID3D11Buffer> buf, staging;
        check(device->CreateBuffer(&d, nullptr, &buf));
        D3D11_UNORDERED_ACCESS_VIEW_DESC vd{};
        vd.ViewDimension = D3D11_UAV_DIMENSION_BUFFER;
        vd.Format = DXGI_FORMAT_R32_TYPELESS;
        vd.Buffer.NumElements = 8;
        vd.Buffer.Flags = D3D11_BUFFER_UAV_FLAG_RAW;
        ComPtr<ID3D11UnorderedAccessView> uav;
        check(device->CreateUnorderedAccessView(buf.Get(), &vd, &uav));
        run(L"peak_cs.hlsl", "CSPeak", t, {0, 0, w, 1, w, 1, 0, 0}, w, {uav.Get()});
        d.BindFlags = d.MiscFlags = 0;
        d.Usage = D3D11_USAGE_STAGING;
        d.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        check(device->CreateBuffer(&d, nullptr, &staging));
        ctx->CopyResource(staging.Get(), buf.Get());
        D3D11_MAPPED_SUBRESOURCE m;
        check(ctx->Map(staging.Get(), 0, D3D11_MAP_READ, 0, &m));
        float channels[4];
        uint64_t sum;
        memcpy(channels, m.pData, 16);
        memcpy(&sum, (char *)m.pData + 16, 8);
        ctx->Unmap(staging.Get(), 0);
        return {channels[0] * 80., channels[1] * 80., channels[2] * 80., channels[3] * 80., 80. * sum / (w * 65536.)};
    }
};
struct Metric
{
    double maxError = 0, limit = 0;
    int count = 0;
};
static map<string, Metric> stats;
static void test(const string &key, double actual, double expected, double limit)
{
    auto &s = stats[key];
    s.count++;
    s.limit = limit;
    double e = abs(actual - expected);
    if (!isfinite(e))
        throw runtime_error("Invalid " + key);
    if (e > limit && s.maxError <= limit)
        fprintf(stderr, "%s: got %.9f expected %.9f\n", key.c_str(), actual, expected);
    s.maxError = max(s.maxError, e);
}
static double refPQ(double nits)
{
    double p = pow(nits / 10000., 2610. / 16384.);
    return pow((3424. / 4096. + 2413. / 128. * p) / (1. + 2392. / 128. * p), 2523. / 32.);
}
static void signals(Lab &lab)
{
    vector<RGBf> rgb;
    for (UINT i = 0; i < 1024; i++)
        rgb.push_back({i / 1023., i / 1023., i / 1023.});
    for (int i = 0; i < 256; i++)
        rgb.push_back({i / 255., ((i * 31) % 256) / 255., ((i * 97) % 256) / 255.});
    auto t = lab.rgb(rgb);
    UINT w = (UINT)rgb.size();
    auto wave = lab.waveform(t, w, 0, 1), parade = lab.waveform(t, w, 1, 1);
    auto hist = lab.histogram(t, w, 1);
    vector<UINT> expected(4096);
    for (UINT i = 0; i < w; i++)
    {
        auto [r, g, b] = rgb[i];
        double channels[] = {.2126 * r + .7152 * g + .0722 * b, r, g, b};
        for (UINT c = 0; c < 4; c++)
        {
            UINT k = (UINT)round(1023. * channels[c]);
            expected[1024 * c + k]++;
            if (c == 0)
                test("wave_code_hits", wave[k * w + i], 1, 0);
            else
                test("parade_code_hits", parade[(1024 * (c - 1) + k) * w + i], 1, 0);
        }
    }
    for (UINT i = 0; i < 4096; i++)
        test("hist_code_count", hist[i], expected[i], 0);
}
static void targets(Lab &lab)
{
    for (int mask = 1; mask < 7; mask++)
    {
        RGBf prim = {double(mask & 1), double((mask >> 1) & 1), double((mask >> 2) & 1)};
        for (double a : {.75, 1.})
        {
            RGBf rgb = prim;
            for (double &v : rgb)
                v *= a;
            auto [r, g, b] = rgb;
            double y = .2126 * r + .7152 * g + .0722 * b;
            for (float scale : {1.f, .83f, .72f})
            {
                auto target = chroma::BarTarget(prim[0], prim[1], prim[2], a, scale);
                test("overlay_709_normalized", target[0], .5 + (b - y) / 1.8556 * scale, 1e-7);
                test("overlay_709_normalized", target[1], .5 - (r - y) / 1.5748 * scale, 1e-7);
                array<double, 2> hit;
                try
                {
                    hit = lab.chroma(lab.rgb({rgb}), 0, 2, scale);
                }
                catch (const runtime_error &e)
                {
                    fprintf(stderr, "bar mask=%d level=%.2f scale=%.2f\n", mask, a, scale);
                    throw;
                }
                for (int i : {0, 1})
                    test("vector_code_bin", hit[i] * 1024., target[i] * 1024., .51);
                double yw = .2627*r + .678*g + .0593*b;
                auto wide = chroma::BarTarget(prim[0], prim[1], prim[2], a, scale, true);
                test("overlay_2020_normalized", wide[0], .5+(b-yw)/1.8814*scale, 1e-7);
                test("overlay_2020_normalized", wide[1], .5-(r-yw)/1.4746*scale, 1e-7);
                auto hit2020 = lab.chroma(lab.rgb({rgb}), 0, 3, scale);
                for (int i : {0, 1})
                    test("vector_2020_bin", hit2020[i]*1024., wide[i]*1024., .51);
            }
        }
    }
    // Significant overshoot must not create an artificial boundary point.
    auto over = lab.decode(lab.rgb({{1., 0., 0.}}), 1, 0, 1);
    test("vector_reject_outside", lab.chroma(over, 0, 2, 1.f, true)[0], 0, 0);
    // Pure red at reference white in the two optional vectorscope encodings.
    auto red = lab.decode(lab.rgb({{1., 0., 0.}}), 1, 0, 0);
    for (int enc : {0, 1})
    {
        array<double, 2> hit;
        try
        {
            hit = lab.chroma(red, 0, enc);
        }
        catch (const runtime_error &e)
        {
            fprintf(stderr, "red encoding=%d\n", enc);
            throw;
        }
        double v = enc ? refPQ(100) : 1.;
        test("vector_encoded_bin", hit[0] * 1024., (.5 - .2126 * v / 1.8556) * 1024., .51);
        test("vector_encoded_bin", hit[1] * 1024., (.5 - .5 * v) * 1024., .51);
    }
    // D65 and the published RGB primary coordinates, not the shader matrix.
    double xy[2][4][2] = {{{.640, .330}, {.300, .600}, {.150, .060}, {.3127, .3290}},
                          {{.708, .292}, {.170, .797}, {.131, .046}, {.3127, .3290}}};
    for (int wide : {0, 1})
        for (int k = 0; k < 4; k++)
        {
            RGBf rgb = {double(k == 0 || k == 3), double(k == 1 || k == 3), double(k == 2 || k == 3)};
            auto src = lab.decode(lab.rgb({rgb}), 1, 0, wide);
            const auto [x, y] = xy[wide][k];
            double d = -2 * x + 12 * y + 3;
            auto p = lab.chroma(src, 1, 2), q = lab.chroma(src, 2, 2);
            test("cie_xy_bin", p[0] * 1024, x / .75 * 1024, 1.);
            test("cie_xy_bin", p[1] * 1024, (1 - y / .85) * 1024, 1.);
            test("cie_uv_bin", q[0] * 1024, 4 * x / d / .62 * 1024, 1.);
            test("cie_uv_bin", q[1] * 1024, (1 - 9 * y / d / .60) * 1024, 1.);
        }
}
static void transfer(Lab &lab)
{
    for (UINT mode = 0; mode < 6; mode++)
    {
        vector<RGBf> grey;
        vector<double> reference;
        for (double v : {0., .01, .04, .18, .5, .75, 1.})
        {
            double level = v, nits = 0;
            switch (mode)
            {
            case 0:
                nits = 100 * pow(v, 2.4);
                break;
            case 1:
                nits = 10000 * v * v * v;
                level = refPQ(nits);
                break;
            case 2:
                nits = 1000 * pow(v <= .5 ? v * v / 3. : (exp((v - .55991073) / .17883277) + .28466892) / 12., 1.2);
                break;
            case 3:
                nits = 100 * (v <= .04045 ? v / 12.92 : pow((v + .055) / 1.055, 2.4));
                break;
            case 4:
                nits = 100 * pow(v, 2.2);
                break;
            case 5:
                nits = 100 * v;
                break;
            }
            grey.push_back({level, level, level});
            reference.push_back(nits);
        }
        if (mode == 1)
            for (double n : {.1, 1., 10., 100., 203., 1000., 4000.})
            {
                double p = refPQ(n);
                grey.push_back({p, p, p});
                reference.push_back(n);
            }
        UINT w = (UINT)grey.size();
        auto linear = lab.decode(lab.rgb(grey), w, mode, mode == 1 || mode == 2);
        auto pixels = lab.read<array<uint16_t, 4>>(linear);
        auto wave = lab.waveform(linear, w, 0, 0), hist = lab.histogram(linear, w, 0);
        double mean = 0;
        for (UINT i = 0; i < w; i++)
        {
            double n = reference[i];
            for (UINT c = 0; c < 3; c++)
                test("transfer_" + to_string(mode) + "_normalized", half_value(pixels[i][c]) * 80 / max(n, 1.),
                     n / max(n, 1.), .002);
            int bin = -1;
            for (int y = 0; y < 1080; y++)
                if (wave[y * w + i])
                {
                    if (bin != -1)
                        throw runtime_error("Non-unique wave bin");
                    bin = y;
                }
            test("wave_PQ_bin", bin, refPQ(n) * 1079., .65);
            mean += n / w;
        }
        for (int c = 0; c < 4; c++)
        {
            auto ref = reference;
            sort(ref.begin(), ref.end());
            size_t j = 0;
            for (int i = 0; i < 1024; i++)
                for (unsigned n = 0; n < hist[c * 1024 + i]; n++)
                    test("hist_PQ_bin", i, refPQ(ref.at(j++)) * 1023, .65);
            test("hist_count", double(j), w, 0);
        }
        auto values = lab.peak(linear, w);
        for (int j = 0; j < 5; j++)
        {
            double n = j == 4 ? mean : *max_element(reference.begin(), reference.end());
            test("peak_average_normalized", values[j] / n, 1., .002);
        }
    }
}
int main(int argc, char **argv)
{
    try
    {
        Lab lab(argc > 1 && string(argv[1]) == "--warp");
        signals(lab);
        targets(lab);
        transfer(lab);
        bool ok = true;
        puts("metric,checks,max_error,limit,result");
        for (auto &[k, s] : stats)
        {
            bool pass = s.maxError <= s.limit;
            printf("%s,%d,%.9f,%.9f,%s\n", k.c_str(), s.count, s.maxError, s.limit, pass ? "PASS" : "FAIL");
            ok &= pass;
        }
        return ok ? 0 : 1;
    }
    catch (const exception &e)
    {
        fprintf(stderr, "Calibration failed: %s\n", e.what());
        return 2;
    }
}
