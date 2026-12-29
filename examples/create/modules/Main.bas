Attribute VB_Name = "Main"
Option Explicit

Public Sub RunExample()
    Dim config As Settings
    Set config = New Settings
    ' Пример нового проекта.
    Debug.Print config.Label
End Sub
