@echo off
setlocal
set "vswhere=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
for /f "usebackq delims=" %%i in (`"%vswhere%" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "vs=%%i"
if not defined vs (
    echo Install Visual Studio 2022 C++ build tools with the Windows SDK. 1>&2
    exit /b 1
)
call "%vs%\VC\Auxiliary\Build\vcvars64.bat" || exit /b 1
cd /d "%~dp0..\..\.." || exit /b 1
if not exist ".local\example-reader" mkdir ".local\example-reader" || exit /b 1
cd .local\example-reader || exit /b 1
cl /nologo /std:c++20 /utf-8 /EHsc /permissive- /W4 /WX /external:anglebrackets /external:W0 /MT /O2 /Brepro ..\..\plugins\examples\reader\reader.cpp windowsapp.lib /link /Brepro /OPT:REF /OPT:ICF
exit /b %errorlevel%
