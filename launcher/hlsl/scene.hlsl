// m3ll0w's Better Larp: the launcher window's picture and the glass over it, in one triangle under the interface.
// Every blur is ready in the picture's own saved copies, so nothing is read back from the screen.
// Colours are worked in sRGB values, as the design was; the target is an sRGB view.
#define SCENE_RS \
    "CBV(b0, visibility=SHADER_VISIBILITY_PIXEL)," \
    "DescriptorTable(SRV(t0, numDescriptors=7), visibility=SHADER_VISIBILITY_PIXEL)," \
    "StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_LINEAR, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP, addressW=TEXTURE_ADDRESS_CLAMP)"
#define MAX_PIECES 16

struct Piece
{
    float4 rect;      // px: left, top, right, bottom
    float4 shape;     // radius px, tint amount, shown 0..1, glow strength
    float4 glow;      // px x, y, radius, rim gain
    float4 stops[3];  // a filled button's gradient; stops[0].a is its strength
};

// The build's name: letters out of a distance picture, "m3ll0w's" white and "Better LARP" of coloured glass.
struct Title
{
    float4 rect;  // px: where the distance picture's part lies
    float4 part;  // that part: uv left, top, right, bottom
    float4 more;  // px a texel, black edge px, shadow px right and down
    float4 color; // px: the coloured letters' left and right, a letter's top and foot
};

cbuffer Scene : register(b0)
{
    float2 viewport;
    float unit;       // px per layout unit
    float fade;       // 0 the first picture, 1 the second
    float4 place[2];  // uv = p * xy + zw
    float4 dark_left; // start px, width px, brightness at the left, brightness everywhere
    float4 dark_low;  // start px, height px, brightness at the bottom, unused
    float4 tint;      // rgb, bend (0 off)
    uint pieces;
    uint titles;
    uint2 pad;
    Piece piece[MAX_PIECES];
    Title title[3];
};

Texture2D<float4> pic[6] : register(t0); // sharp, near, soft of the first; of the second
Texture2D<float4> letters : register(t6);
SamplerState linear_clamp : register(s0);

[RootSignature(SCENE_RS)]
float4 vs_scene(uint id : SV_VertexID) : SV_Position
{
    return float4(id == 1 ? 3.0 : -1.0, id == 2 ? -3.0 : 1.0, 0.0, 1.0);
}

float sq(float x)
{
    return x * x;
}

float3 look(uint copy, float2 p)
{
    float3 a = fade < 1.0 ? pic[copy].SampleLevel(linear_clamp, p * place[0].xy + place[0].zw, 0).rgb : 0.0;
    float3 b = fade > 0.0 ? pic[copy + 3].SampleLevel(linear_clamp, p * place[1].xy + place[1].zw, 0).rgb : 0.0;
    return lerp(a, b, fade);
}

float3 darkened(float3 c, float2 p)
{
    float a = saturate((p.x - dark_left.x) / dark_left.y);
    float b = saturate((p.y - dark_low.x) / dark_low.y);
    float f = lerp(dark_left.z, 1.0, a) * lerp(1.0, dark_low.z, b * b * (3.0 - 2.0 * b)) * dark_left.w;
    return lerp(float3(0.0627, 0.0549, 0.1255), c, f);
}

float round_rect(float2 p, float4 r, float radius)
{
    float2 he = (r.zw - r.xy) * 0.5;
    float rr = min(radius, min(he.x, he.y));
    float2 q = abs(p - (r.xy + r.zw) * 0.5) - he + rr;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rr;
}

float3 glass(float3 under, float2 p, Piece g)
{
    float2 size = g.rect.zw - g.rect.xy;
    float shown = g.shape.z;
    float d = round_rect(p, g.rect, g.shape.x) / unit;
    // The shadow: soft and low, and a tight one where the glass touches.
    float low = round_rect(p - float2(0.0, 9.0 * unit), g.rect, g.shape.x) / unit;
    float away = saturate(0.5 + d * unit);
    under *= 1.0 - 0.25 * shown * away * smoothstep(17.0, -15.0, low);
    under *= 1.0 - 0.22 * shown * away * exp(-max(d, 0.0) / 2.0);
    if (d > 1.0)
        return under;

    float e = 0.5;
    float2 n = float2(round_rect(p + float2(e, 0.0), g.rect, g.shape.x) - round_rect(p - float2(e, 0.0), g.rect, g.shape.x),
                      round_rect(p + float2(0.0, e), g.rect, g.shape.x) - round_rect(p - float2(0.0, e), g.rect, g.shape.x));
    n /= max(length(n), 1e-4);
    float bevel = min(22.0, 0.34 * min(size.x, size.y) / unit);
    float t = saturate(-d / bevel);
    float k = 1.0 - sqrt(saturate(2.0 * t - t * t));
    float2 offset = n * k * bevel * 2.1 * unit * tint.a * shown;
    float3 body = darkened(look(2, p - offset), p);
    if (tint.a > 0.0 && k > 0.004)
    {
        float3 edge = float3(look(1, p - offset * 0.93).r, look(1, p - offset).g, look(1, p - offset * 1.07).b);
        body = lerp(body, darkened(edge, p), saturate(k * 2.1) * 0.90);
    }
    float grey = dot(body, float3(0.2126, 0.7152, 0.0722));
    body = max(lerp(grey.xxx, body, 1.5), 0.0) * 0.86;
    body = min(body, 0.62) + max(body - 0.62, 0.0) * 0.45;
    body = lerp(body, tint.rgb, g.shape.y * (1.0 - 0.45 * k));
    float v = (p.y - g.rect.y) / max(size.y, 1.0);
    body += 0.045 * exp(-5.0 * v);
    if (g.stops[0].a > 0.0)
    {
        float u = saturate((p.x - g.rect.x) / max(size.x, 1.0) * 0.86 + v * 0.14);
        float3 fill = u < 0.5 ? lerp(g.stops[0].rgb, g.stops[1].rgb, u * 2.0) : lerp(g.stops[1].rgb, g.stops[2].rgb, u * 2.0 - 1.0);
        body = lerp(body, fill, g.stops[0].a);
    }
    float2 at = (p - g.glow.xy) / max(g.glow.z, 1.0);
    body += g.shape.w * exp(-dot(at, at) * 2.5);
    body *= 1.0 - 0.24 * exp(-sq((d + 3.0) / 1.6));
    float facing = dot(n, normalize(float2(-0.55, -0.83)));
    float lobe = pow(saturate(facing), 2.2) + 0.62 * pow(saturate(-facing), 3.0);
    float rim = saturate(exp(-sq((d + 0.95) / 0.72)) * (0.16 + 0.80 * lobe) * g.glow.w);
    body += (1.0 - saturate(body)) * rim;
    return lerp(under, saturate(body), saturate(0.5 - d * unit) * shown);
}

// How far p is from the nearest letter edge, in px (negative inside).
float letter(Title t, float2 p)
{
    float2 at = (p - t.rect.xy) / (t.rect.zw - t.rect.xy);
    if (any(at < 0.0) || any(at > 1.0))
        return 1e3;
    float2 uv = lerp(t.part.xy, t.part.zw, at);
    return (letters.SampleLevel(linear_clamp, uv, 0).r * 255.0 - 128.0) / 8.0 * t.more.x;
}

float3 name(float3 under, float2 p, Title t)
{
    float reach = t.more.y + max(t.more.z, t.more.w) + 2.0;
    if (any(p < t.rect.xy - reach) || any(p > t.rect.zw + reach))
        return under;
    float d = letter(t, p);
    float behind = min(d, letter(t, p - t.more.zw));
    float3 c = lerp(under, 0.0, saturate(0.5 + t.more.y - behind));
    if (d > 1.0)
        return c;
    float e = max(t.more.x, 0.75);
    float2 n = float2(letter(t, p + float2(e, 0.0)) - letter(t, p - float2(e, 0.0)), letter(t, p + float2(0.0, e)) - letter(t, p - float2(0.0, e)));
    n /= max(length(n), 1e-4);
    float high = t.color.w - t.color.z;
    float v = saturate((p.y - t.color.z) / high);
    float3 body = 1.0;
    if (p.x >= t.color.x)
    {
        // Glass: the picture bends in at the letter's edge and shows through its colour.
        float bevel = high * 0.17;
        float s = saturate(-d / bevel);
        float k = 1.0 - sqrt(saturate(2.0 * s - s * s));
        float2 offset = n * k * bevel * 2.4;
        float3 seen = lerp(look(2, p - offset), look(1, p - offset), 0.35 + 0.55 * k);
        float grey = dot(seen, float3(0.2126, 0.7152, 0.0722));
        seen = max(lerp(grey.xxx, seen, 1.35), 0.0);
        float u = saturate((p.x - t.color.x) / (t.color.y - t.color.x));
        const float3 a = float3(1.0, 0.7725, 0.4510), b = float3(1.0, 0.5686, 0.5176), f = float3(1.0, 0.4588, 0.7137);
        float3 tone = u < 0.5 ? lerp(a, b, u * 2.0) : lerp(b, f, u * 2.0 - 1.0);
        // Through coloured glass: light takes its colour; a share of the colour itself keeps it as bright as the artwork.
        float big = saturate((high - 14.0) / 26.0); // small letters keep more of the plain colour
        body = lerp(tone, tone * (0.62 + 0.72 * seen), lerp(0.28, 0.55, big));
        // Lit from above, deeper toward the foot, with a soft gloss over the upper half.
        body *= 1.10 - lerp(0.16, 0.26, big) * v * v;
        float gloss = smoothstep(0.52, 0.40, v + 0.05 * sin((p.x - t.color.x) / high * 1.3));
        body += (1.0 - saturate(body)) * gloss * (0.30 - 0.32 * v);
        body *= 1.0 - lerp(0.06, 0.20, big) * exp(-sq((d + high * 0.055) / (high * 0.028)));
        float facing = dot(n, normalize(float2(-0.5, -0.86)));
        float lobe = pow(saturate(facing), 1.6) + 0.55 * pow(saturate(-facing), 3.0);
        body += (1.0 - saturate(body)) * exp(-sq((d + high * 0.020) / max(high * 0.018, 0.6))) * (0.12 + 0.88 * lobe);
    }
    return lerp(c, saturate(body), saturate(0.5 - d));
}

float3 srgb_to_linear(float3 c)
{
    return lerp(c / 12.92, pow((c + 0.055) / 1.055, 2.4), step(0.04045, c));
}

float4 ps_scene(float4 pos : SV_Position) : SV_Target
{
    float2 p = pos.xy;
    float3 c = darkened(look(0, p), p);
    for (uint i = 0; i < min(pieces, MAX_PIECES); i++)
    {
        float reach = 28.0 * unit;
        float4 r = piece[i].rect;
        if (piece[i].shape.z > 0.0 && all(p > r.xy - reach) && all(p < r.zw + reach))
            c = glass(c, p, piece[i]);
    }
    for (uint j = 0; j < min(titles, 3u); j++)
        c = name(c, p, title[j]);
    // Half a step of noise, so that the wide blurs show no bands.
    float noise = frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
    c += (noise - 0.5) / 255.0;
    return float4(srgb_to_linear(saturate(c)), 1.0);
}
