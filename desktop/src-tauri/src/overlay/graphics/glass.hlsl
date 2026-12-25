// Same panel optics as optics.rs. Input is the visible, redacted panel only.
cbuffer Lens : register(b0) {
    float2 size, texel;
    float radius, scale, dark, pairs;
    // Adjacent Gaussian taps share one hardware-filtered fetch.
    float4 kernel[33];
};
Texture2D<float4> source : register(t0);
Texture2D<float4> low : register(t1);
Texture2D<float4> high : register(t2);
RWTexture2D<float4> dst : register(u0);
RWTexture2D<float4> fine : register(u1);
SamplerState linearClamp : register(s0);

float3 sampleAt(Texture2D<float4> img, float2 p) {
    // The scratch surface can be larger than the active glass patch.
    float2 uv=(clamp(p, 0, size-1)+0.5)*texel;
    return img.SampleLevel(linearClamp, uv, 0).rgb;
}

float3 around(Texture2D<float4> img, float2 p, float2 offset) {
    return sampleAt(img,p-offset) + sampleAt(img,p+offset);
}

void blur(int2 p, int2 axis, bool first) {
    if (any(p >= int2(size))) return;
    float3 center = first ? source[p].bgr : low[p].rgb;
    float3 a = center * kernel[0].x;
    float3 b = (first ? center : high[p].rgb) * kernel[0].z;
    [loop] for (int i = 1; i <= int(pairs); ++i) {
        float4 tap = kernel[i];
        float2 offset = axis * tap.y;
        a += (first ? around(source,p,offset).bgr : around(low,p,offset)) * tap.x;
        if (tap.z > 0) {
            offset = axis * tap.w;
            b += (first ? around(source,p,offset).bgr : around(high,p,offset)) * tap.z;
        }
    }
    dst[p] = float4(a, 1);
    fine[p] = float4(b, 1);
}

[numthreads(8, 8, 1)]
void horizontal(uint3 id : SV_DispatchThreadID) { blur(id.xy, int2(1,0), true); }
[numthreads(8, 8, 1)]
void vertical(uint3 id : SV_DispatchThreadID) { blur(id.xy, int2(0,1), false); }

float sq(float x) { return x*x; }

[numthreads(8, 8, 1)]
void refract(uint3 id : SV_DispatchThreadID) {
    int2 p = id.xy;
    if (any(p >= int2(size))) return;
    float2 extent = size * 0.5;
    float2 pos = p + 0.5 - extent;
    float2 uv = abs(pos) - extent + radius;
    float2 v = max(uv, 0);
    float len = length(v);
    float d = radius - len - min(max(uv.x, uv.y), 0);
    if (d <= -0.5) { dst[p] = source[p]; return; }
    float2 n = (pos >= 0 ? 1.0 : -1.0) *
        (len > 0 ? v / len : (uv.x > uv.y ? float2(1,0) : float2(0,1)));
    float curve = 1 - smoothstep(0, max(1, min(radius, 12 * scale)), d);
    float pull = min(radius, 25 * scale) * pow(abs(curve), 1.6);
    float2 at = p - pos * 0.022 - n * pull;
    float3 seen = sampleAt(low, at);
    if (curve > 0) {
        float2 split = n * pull * 0.039;
        float3 edge = float3(sampleAt(high, at - split).r, sampleAt(high, at).g, sampleAt(high, at + split).b);
        seen = lerp(seen, edge, curve);
    }
    float3 weights = float3(0.2126, 0.7152, 0.0722);
    float luma = dot(weights, seen);
    float3 scene = lerp(luma.xxx, seen, 1.44);
    float trans = 0.98 * rsqrt(1 + 7.45 * dot(weights, scene * scene));
    float3 tint = dark ? lerp(float3(0.065,0.09,0.126), scene, lerp(trans, 1, 0.77 * curve))
                       : lerp(float3(0.97,0.982,1), scene, 0.414 + 0.21 * luma + 0.367 * curve);
    float z = d / scale;
    float light = -dot(n, float2(0.52, 0.854));
    float spec = pow(abs(light), 5);
    float rim = exp(-sq((z - 0.59) / 0.64));
    float reflectance = rim * (0.16 + 0.47 * spec + 0.24 * max(light,0))
                      + curve * (0.017 + 0.125 * spec + 0.053 * max(light,0));
    float3 col = lerp(tint, float3(0.95,0.985,1), saturate(reflectance));
    col *= 1 - 0.115 * exp(-sq((z - 2.1) / 1.35));
    col += 0.011 * (1 - pos.y / extent.y);
    col += float3(0.088,0.081,0.072) * exp(-sq((z - 3.7) / 1.8)) * max(-light,0);
    dst[p] = float4(lerp(source[p].rgb, col.bgr, saturate(d + 0.5)), 1);
}
