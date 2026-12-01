; EasyIDE NSIS 安装钩子：注册 Windows 默认打开方式与右键菜单（HKCU 当前用户，无需管理员）
; 支持格式：.java / .pom / .xml / .md / .markdown / .canvas；卸载时自动清理（绝不破坏其他软件关联）

!macro EASYIDE_REG_EXT EXT PROGID DESC
  ; 1) ProgID：图标与打开命令
  WriteRegStr HKCU "Software\Classes\${PROGID}" "" "${DESC}"
  WriteRegStr HKCU "Software\Classes\${PROGID}\DefaultIcon" "" "$INSTDIR\EasyIDE.exe,0"
  WriteRegStr HKCU "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\EasyIDE.exe" "%1"'

  ; 2) 右键菜单直达项："用 EasyIDE 打开"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\EasyIDE" "" "用 EasyIDE 打开"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\EasyIDE" "Icon" "$INSTDIR\EasyIDE.exe"
  WriteRegStr HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\EasyIDE\command" "" '"$INSTDIR\EasyIDE.exe" "%1"'

  ; 3) 打开方式候选列表 + Windows 默认应用 Capabilities 注册
  WriteRegStr HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}" ""
  WriteRegStr HKCU "Software\Classes\Applications\EasyIDE.exe\SupportedTypes" ".${EXT}" ""
  WriteRegStr HKCU "Software\EasyIDE\Capabilities\FileAssociations" ".${EXT}" "${PROGID}"
!macroend

!macro EASYIDE_UNREG_EXT EXT PROGID
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\EasyIDE"
  DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "${PROGID}"
  DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "EasyIDE.file"
  ; 若当前扩展名默认关联正是 EasyIDE，则清空以免残留悬空 ProgID
  ReadRegStr $0 HKCU "Software\Classes\.${EXT}" ""
  StrCmp $0 "${PROGID}" 0 +2
    DeleteRegValue HKCU "Software\Classes\.${EXT}" ""
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; 随主程序一并打包安装 easyide-cli.exe（便于外部 Agent 与 MCP 直连）
  SetOutPath "$INSTDIR"
  File /nonfatal "..\..\easyide-cli.exe"

  ; 应用级注册（使 Windows 10/11 设置 → 默认应用 可直接按应用或按后缀选择 EasyIDE）
  WriteRegStr HKCU "Software\Classes\Applications\EasyIDE.exe\shell\open\command" "" '"$INSTDIR\EasyIDE.exe" "%1"'
  WriteRegStr HKCU "Software\EasyIDE\Capabilities" "ApplicationName" "EasyIDE"
  WriteRegStr HKCU "Software\EasyIDE\Capabilities" "ApplicationDescription" "轻量极速 AI 代码与 Markdown 文档 IDE"
  WriteRegStr HKCU "Software\RegisteredApplications" "EasyIDE" "Software\EasyIDE\Capabilities"

  !insertmacro EASYIDE_REG_EXT "java" "EasyIDE.java" "Java 源代码文件 (EasyIDE)"
  !insertmacro EASYIDE_REG_EXT "pom" "EasyIDE.pom" "Maven POM 文件 (EasyIDE)"
  !insertmacro EASYIDE_REG_EXT "xml" "EasyIDE.xml" "XML 配置文件 (EasyIDE)"
  !insertmacro EASYIDE_REG_EXT "md" "EasyIDE.md" "Markdown 文档 (EasyIDE)"
  !insertmacro EASYIDE_REG_EXT "markdown" "EasyIDE.md" "Markdown 文档 (EasyIDE)"
  !insertmacro EASYIDE_REG_EXT "canvas" "EasyIDE.canvas" "EasyIDE 画布"

  ; 通知资源管理器立即刷新文件关联与图标缓存（SHCNE_ASSOCCHANGED = 0x08000000）
  System::Call 'shell32.dll::SHChangeNotify(l 0x08000000, i 0, p 0, p 0)'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  Delete "$INSTDIR\easyide-cli.exe"

  !insertmacro EASYIDE_UNREG_EXT "java" "EasyIDE.java"
  !insertmacro EASYIDE_UNREG_EXT "pom" "EasyIDE.pom"
  !insertmacro EASYIDE_UNREG_EXT "xml" "EasyIDE.xml"
  !insertmacro EASYIDE_UNREG_EXT "md" "EasyIDE.md"
  !insertmacro EASYIDE_UNREG_EXT "markdown" "EasyIDE.md"
  !insertmacro EASYIDE_UNREG_EXT "canvas" "EasyIDE.canvas"

  DeleteRegKey HKCU "Software\Classes\EasyIDE.java"
  DeleteRegKey HKCU "Software\Classes\EasyIDE.pom"
  DeleteRegKey HKCU "Software\Classes\EasyIDE.xml"
  DeleteRegKey HKCU "Software\Classes\EasyIDE.md"
  DeleteRegKey HKCU "Software\Classes\EasyIDE.canvas"
  DeleteRegKey HKCU "Software\Classes\EasyIDE.file"
  DeleteRegKey HKCU "Software\Classes\Applications\EasyIDE.exe"
  DeleteRegValue HKCU "Software\RegisteredApplications" "EasyIDE"
  DeleteRegKey HKCU "Software\EasyIDE"

  System::Call 'shell32.dll::SHChangeNotify(l 0x08000000, i 0, p 0, p 0)'
!macroend
