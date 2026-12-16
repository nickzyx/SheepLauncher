cmake_minimum_required(VERSION 3.24)
project(SheepLoginQr LANGUAGES CXX)

include(FetchContent)

set(nayuki_url https://codeload.github.com/nayuki/QR-Code-generator/tar.gz/refs/tags/v1.8.0)
set(opencv_url https://codeload.github.com/opencv/opencv/tar.gz/refs/tags/4.13.0)
if(SHEEP_QR_ARCHIVE_DIR)
    set(nayuki_url "${SHEEP_QR_ARCHIVE_DIR}/nayuki.tar.gz")
    set(opencv_url "${SHEEP_QR_ARCHIVE_DIR}/opencv.tar.gz")
endif()

FetchContent_Declare(nayuki
    URL "${nayuki_url}"
    URL_HASH SHA256=2ec0a4d33d6f521c942eeaf473d42d5fe139abcfa57d2beffe10c5cf7d34ae60
    SOURCE_SUBDIR cpp
)
FetchContent_Declare(opencv
    URL "${opencv_url}"
    URL_HASH SHA256=1d40ca017ea51c533cf9fd5cbde5b5fe7ae248291ddf2af99d4c17cf8e13017d
)

set(BUILD_SHARED_LIBS OFF CACHE BOOL "")
set(BUILD_LIST core,imgproc CACHE STRING "")
set(BUILD_TESTS OFF CACHE BOOL "")
set(BUILD_PERF_TESTS OFF CACHE BOOL "")
set(BUILD_EXAMPLES OFF CACHE BOOL "")
set(BUILD_opencv_apps OFF CACHE BOOL "")
set(BUILD_ZLIB OFF CACHE BOOL "" FORCE)
set(WITH_ADE OFF CACHE BOOL "" FORCE)
set(WITH_CAROTENE OFF CACHE BOOL "" FORCE)
set(WITH_IPP OFF CACHE BOOL "")
set(WITH_KLEIDICV OFF CACHE BOOL "" FORCE)
set(WITH_OPENCL OFF CACHE BOOL "")
set(WITH_LAPACK OFF CACHE BOOL "")
set(WITH_EIGEN OFF CACHE BOOL "")
set(WITH_ITT OFF CACHE BOOL "")
FetchContent_MakeAvailable(nayuki opencv)

add_library(sheep_login_qr STATIC login_qr.cpp "${nayuki_SOURCE_DIR}/cpp/qrcodegen.cpp")
target_compile_features(sheep_login_qr PRIVATE cxx_std_17)
target_include_directories(sheep_login_qr PRIVATE
    "${nayuki_SOURCE_DIR}/cpp"
    "${opencv_SOURCE_DIR}/modules/core/include"
    "${opencv_SOURCE_DIR}/modules/imgproc/include"
    "${CMAKE_CURRENT_BINARY_DIR}"
)
target_link_libraries(sheep_login_qr PRIVATE opencv_imgproc)

set_target_properties(sheep_login_qr opencv_core opencv_imgproc
    PROPERTIES ARCHIVE_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/lib"
)
