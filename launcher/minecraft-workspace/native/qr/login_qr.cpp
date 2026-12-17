#include "qrcodegen.hpp"

#include <cstddef>
#include <cstdint>
#include <opencv2/imgproc.hpp>
#include <string>

namespace {
void fillRoundedSquare(cv::Mat& image, cv::Rect square, int radius, const cv::Scalar& color)
{
    const int inner = square.width - 2 * radius;
    cv::rectangle(image, cv::Rect(square.x + radius, square.y, inner, square.height), color, cv::FILLED);
    cv::rectangle(image, cv::Rect(square.x, square.y + radius, square.width, inner), color, cv::FILLED);
    for (const int y : {square.y + radius, square.y + square.height - radius - 1}) {
        for (const int x : {square.x + radius, square.x + square.width - radius - 1}) {
            cv::circle(image, cv::Point(x, y), radius, color, cv::FILLED, cv::LINE_AA);
        }
    }
}
}

extern "C" int mw_login_qr(const std::uint8_t* link, std::size_t length, std::uint8_t* pixels, std::size_t capacity) noexcept
{
    constexpr int module = 24;
    constexpr int quietZone = 4;
    constexpr int logoModules = 7;
    constexpr int finderModules = 7;
    constexpr int dotRadius = 10;
    constexpr int subpixelShift = 1;

    try {
        const std::string text(reinterpret_cast<const char*>(link), length);
        const auto qr = qrcodegen::QrCode::encodeText(text.c_str(), qrcodegen::QrCode::Ecc::HIGH);
        const int modules = qr.getSize();
        const int side = (modules + 2 * quietZone) * module;
        if (static_cast<std::size_t>(side) * side > capacity) {
            return 0;
        }

        const cv::Scalar black(0);
        const cv::Scalar white(255);
        cv::Mat image(side, side, CV_8UC1, pixels);
        image.setTo(white);

        cv::Mat dot(module, module, CV_8UC1, white);
        cv::circle(dot, cv::Point(module - 1, module - 1), dotRadius << subpixelShift, black, cv::FILLED, cv::LINE_AA, subpixelShift);

        const int farFinder = modules - finderModules;
        for (int y = 0; y < modules; ++y) {
            for (int x = 0; x < modules; ++x) {
                const bool finder = (x < finderModules && (y < finderModules || y >= farFinder)) ||
                                    (x >= farFinder && y < finderModules);
                if (finder || !qr.getModule(x, y)) {
                    continue;
                }
                const cv::Rect cell((x + quietZone) * module, (y + quietZone) * module, module, module);
                dot.copyTo(image(cell));
            }
        }

        for (const auto& corner : {cv::Point(0, 0), cv::Point(farFinder, 0), cv::Point(0, farFinder)}) {
            const int x = (corner.x + quietZone) * module;
            const int y = (corner.y + quietZone) * module;
            fillRoundedSquare(image, cv::Rect(x, y, 7 * module, 7 * module), 7 * module / 4, black);
            fillRoundedSquare(image, cv::Rect(x + module, y + module, 5 * module, 5 * module), module, white);
            fillRoundedSquare(image, cv::Rect(x + 2 * module, y + 2 * module, 3 * module, 3 * module), 3 * module / 4, black);
        }

        const int logoOrigin = (quietZone + (modules - logoModules) / 2) * module;
        cv::rectangle(image, cv::Rect(logoOrigin, logoOrigin, logoModules * module, logoModules * module), white, cv::FILLED);
        return side;
    } catch (...) {
        return 0;
    }
}
