VERSION 1.0 CLASS
BEGIN
  MultiUse = -1  'True
END
Attribute VB_Name = "SmokeCounter"
Attribute VB_GlobalNameSpace = False
Attribute VB_Creatable = False
Attribute VB_PredeclaredId = False
Attribute VB_Exposed = False
Option Explicit

Private m_value As Long

Public Sub Add(ByVal amount As Long)
    m_value = m_value + amount
End Sub

Public Property Get Value() As Long
    Value = m_value
End Property

Public Sub Reset()
    m_value = 0
End Sub
