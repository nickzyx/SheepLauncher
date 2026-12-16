######## Configure the file with build properties ########

if(SHEEP_BACKEND)
    set(Launcher_Name "SheepLauncher")
    set(Launcher_DisplayName "SheepLauncher")
    set(Launcher_APP_BINARY_NAME "sheep-backend")
    set(Launcher_Domain "localhost")
    set(Launcher_AppID "local.sheeplauncher.backend")
    set(Launcher_LOGIN_CALLBACK_URL "")
    set(Launcher_Git "https://github.com/sheepcomputer/SheepLauncher")
    set(Launcher_SVGFileName "blue.svg")
    set(Launcher_ENVName "SHEEP")
endif()

configure_file("${CMAKE_CURRENT_SOURCE_DIR}/BuildConfig.cpp.in" "${CMAKE_CURRENT_BINARY_DIR}/BuildConfig.cpp")

add_library(BuildConfig STATIC
    BuildConfig.h
    ${CMAKE_CURRENT_BINARY_DIR}/BuildConfig.cpp
)

target_link_libraries(BuildConfig Qt${QT_VERSION_MAJOR}::Core)
target_include_directories(BuildConfig PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}")
