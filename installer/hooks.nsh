; MJ Fast Get DM - NSIS o'rnatuvchi hook'lari (Tauri 2).
; O'rnatilgandan keyin brauzer ko'prigini ro'yxatdan o'tkazadi,
; o'chirishdan oldin ro'yxatdan chiqaradi.

!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\resources\install-native-host.ps1"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\resources\uninstall-native-host.ps1"'
!macroend
