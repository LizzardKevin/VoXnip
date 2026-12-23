#define NOMINMAX
#include <winrt/Windows.Data.Json.h>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Graphics.Imaging.h>
#include <winrt/Windows.Globalization.h>
#include <winrt/Windows.Media.Ocr.h>
#include <winrt/Windows.Storage.Streams.h>
#include <algorithm>
#include <array>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <io.h>
#include <string>
#include <vector>

using namespace winrt::Windows::Graphics::Imaging;
using namespace winrt::Windows::Storage::Streams;
using namespace winrt::Windows::Data::Json;
using winrt::Windows::Media::Ocr::OcrEngine;

constexpr size_t max_input = 64 * 1024 * 1024;
constexpr size_t max_reply = 1024 * 1024;
constexpr char failed[] = R"({"error":"failed"})";
constexpr char unavailable[] = R"({"error":"unavailable"})";

std::vector<uint8_t> read_input() {
    std::vector<uint8_t> bytes;
    uint8_t block[65536];
    while (size_t n = std::fread(block, 1, sizeof(block), stdin)) {
        if (n > max_input - bytes.size()) return {};
        bytes.insert(bytes.end(), block, block + n);
    }
    if (std::ferror(stdin)) return {};
    return bytes;
}

uint32_t big_endian(const uint8_t* p) {
    return uint32_t(p[0]) << 24 | uint32_t(p[1]) << 16 | uint32_t(p[2]) << 8 | p[3];
}

// Windows can still decode an image with a damaged PNG chunk.
uint32_t png_crc(const uint8_t* bytes, size_t size) {
    static constexpr auto table = [] {
        std::array<uint32_t, 256> values{};
        for (uint32_t i = 0; i < values.size(); ++i) {
            uint32_t c = i;
            for (int bit = 0; bit < 8; ++bit)
                c = (c >> 1) ^ ((c & 1) ? 0xedb88320u : 0u);
            values[i] = c;
        }
        return values;
    }();
    uint32_t crc = 0xffffffffu;
    for (size_t i = 0; i < size; ++i)
        crc = table[(crc ^ bytes[i]) & 255] ^ (crc >> 8);
    return ~crc;
}

// The system decoder can accept trailing data and read only the first frame.
// Admit one complete static PNG and bound its dimensions before decoding.
bool one_png(const std::vector<uint8_t>& bytes) {
    constexpr uint8_t start[] = {137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 'I', 'H', 'D', 'R'};
    if (bytes.size() < 33 || std::memcmp(bytes.data(), start, sizeof(start))) return false;
    const auto width = big_endian(bytes.data() + 16), height = big_endian(bytes.data() + 20);
    if (!width || !height || width > 16384 || height > 16384 || width * height > 16777216)
        return false;
    for (size_t pos = 8; bytes.size() - pos >= 12;) {
        const auto len = big_endian(bytes.data() + pos);
        const auto type = bytes.data() + pos + 4;
        if (len > bytes.size() - pos - 12 || !std::memcmp(type, "acTL", 4)) return false;
        if (pos != 8 && !std::memcmp(type, "IHDR", 4)) return false;
        if (png_crc(type, len + 4) != big_endian(type + len + 4)) return false;
        pos += len + 12;
        if (!std::memcmp(type, "IEND", 4)) return len == 0 && pos == bytes.size();
    }
    return false;
}

SoftwareBitmap decode(const std::vector<uint8_t>& bytes, uint32_t limit) {
    InMemoryRandomAccessStream stream;
    DataWriter writer(stream);
    writer.WriteBytes(bytes);
    writer.StoreAsync().get();
    writer.DetachStream();
    stream.Seek(0);
    auto decoder = BitmapDecoder::CreateAsync(BitmapDecoder::PngDecoderId(), stream).get();
    auto width = decoder.PixelWidth(), height = decoder.PixelHeight();
    const auto edge = std::max(width, height);
    BitmapTransform transform;
    if (edge > limit) {
        width = std::max(1u, width * limit / edge);
        height = std::max(1u, height * limit / edge);
        transform.ScaledWidth(width);
        transform.ScaledHeight(height);
        transform.InterpolationMode(BitmapInterpolationMode::NearestNeighbor);
    }
    auto rgba = decoder.GetPixelDataAsync(BitmapPixelFormat::Rgba8, BitmapAlphaMode::Straight,
        transform, ExifOrientationMode::IgnoreExifOrientation,
        ColorManagementMode::DoNotColorManage).get().DetachPixelData();

    // Composite onto white so OCR cannot recover RGB hidden by transparency.
    const auto count = width * height;
    if (rgba.size() != count * 4) throw winrt::hresult_invalid_argument();
    Buffer gray(count);
    gray.Length(gray.Capacity());
    auto dest = gray.data();
    for (uint32_t i = 0; i < count; ++i) {
        const auto p = rgba.data() + 4 * i;
        const auto y = (77 * p[0] + 150 * p[1] + 29 * p[2]) >> 8;
        dest[i] = static_cast<uint8_t>(255 - (255 - y) * p[3] / 255);
    }
    return SoftwareBitmap::CreateCopyFromBuffer(gray, BitmapPixelFormat::Gray8, width, height);
}

std::string recognize(const std::vector<uint8_t>& bytes) {
    if (!one_png(bytes)) return failed;
    OcrEngine engine{nullptr};
    uint32_t limit;
    try {
        winrt::init_apartment();
        engine = OcrEngine::TryCreateFromLanguage(winrt::Windows::Globalization::Language(L"zh-Hans"));
        if (!engine) engine = OcrEngine::TryCreateFromUserProfileLanguages();
        if (!engine) return unavailable;
        limit = OcrEngine::MaxImageDimension();
    } catch (const winrt::hresult_error&) {
        return unavailable;
    }

    auto result = engine.RecognizeAsync(decode(bytes, limit)).get();
    std::wstring text;
    for (auto line : result.Lines()) {
        if (!text.empty()) text += L'\n';
        // Windows separates individual Han characters with token spaces.
        auto han = [](wchar_t c) { return c >= 0x4e00 && c <= 0x9fff; };
        auto value = line.Text();
        for (uint32_t i = 0; i < value.size(); ++i) {
            if (value[i] == L' ' && i && i + 1 < value.size() &&
                han(value[i - 1]) && han(value[i + 1])) continue;
            text += value[i];
        }
    }
    JsonObject reply;
    reply.Insert(L"text", JsonValue::CreateStringValue(text));
    auto json = winrt::to_string(reply.Stringify());
    return json.size() < max_reply ? json : failed;
}

int main() {
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);
    try {
        std::puts(recognize(read_input()).c_str());
    } catch (...) {
        std::puts(failed);
    }
}
