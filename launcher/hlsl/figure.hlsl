// m3ll0w's Better Larp: a character on the Characters page. Drawn into a picture of its own with smooth edges
// (4 samples), then laid over the glass. Built by tools/build-scene-shader.ps1.
#define FIGURE_RS \
    "RootFlags(ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT)," \
    "RootConstants(num32BitConstants=16, b0)," \
    "DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL)"

cbuffer Figure : register(b0)
{
    float2 turn;   // cosine and sine of how far it has turned
    float2 lean;   // cosine and sine of how far the view looks down
    float2 scale;  // from metres to the picture, at a distance of 1
    float middle;  // height of its middle, m
    float away;    // from the eye to its middle, m
    float2 corner; // px: the picture's place in the window
    float shown;   // 0 to 1
    float reach;   // no point is farther than this from its middle, m
};
Texture2D<float4> drawn : register(t0);

struct Point
{
    float4 at : SV_Position;
    float3 place : PLACE;   // from the eye: right, up, towards it
    float3 normal : NORMAL;
    float3 color : COLOR;
};

float3 seen(float3 v)
{
    // It stands with its face to -y, where the eye is.
    float across = v.x * turn.x - v.y * turn.y, toward = -v.x * turn.y - v.y * turn.x;
    return float3(across, v.z * lean.x - toward * lean.y, toward * lean.x + v.z * lean.y);
}

[RootSignature(FIGURE_RS)]
Point vs_figure(float3 at : POSITION, float4 normal : NORMAL, float4 color : COLOR)
{
    Point o;
    o.place = seen(at - float3(0.0, 0.0, middle));
    float w = away - o.place.z;
    float nearest = max(away - reach, 0.05), farthest = away + reach;
    o.at = float4(o.place.xy * scale, (w - nearest) * farthest / (farthest - nearest), w);
    o.normal = seen(normal.xyz);
    o.color = pow(color.rgb, 2.2);
    return o;
}

float4 ps_figure(Point i) : SV_Target
{
    float3 eye = normalize(float3(0.0, 0.0, away) - i.place);
    // Cloth is seen from its inside too: the light always falls on the side that is looked at.
    float3 flat_side = cross(ddx(i.place), ddy(i.place));
    flat_side *= dot(flat_side, eye) < 0.0 ? -1.0 : 1.0;
    float3 n = normalize(i.normal);
    n *= dot(n, flat_side) < 0.0 ? -1.0 : 1.0;
    float key = saturate(dot(n, normalize(float3(-0.45, 0.6, 0.75))));
    float back = pow(1.0 - saturate(dot(n, eye)), 3.0) * saturate(0.6 + n.y * 0.4);
    float3 sky = lerp(float3(0.20, 0.17, 0.30), float3(0.46, 0.46, 0.56), n.y * 0.5 + 0.5);
    return float4(i.color * (sky + key * float3(0.98, 0.94, 0.88)) + back * float3(0.10, 0.09, 0.16), 1.0);
}

[RootSignature(FIGURE_RS)]
float4 vs_lay(uint id : SV_VertexID) : SV_Position
{
    return float4(id == 1 ? 3.0 : -1.0, id == 2 ? -3.0 : 1.0, 0.0, 1.0);
}

float4 ps_lay(float4 at : SV_Position) : SV_Target
{
    return drawn.Load(int3(at.xy - corner, 0)) * shown;
}
